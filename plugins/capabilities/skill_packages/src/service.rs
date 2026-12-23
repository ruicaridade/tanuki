use std::collections::{HashMap, HashSet};

use secrecy::{ExposeSecret, SecretString};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::schema::skill::SkillName;
use tanuki::secrets::SecretSeal;

use crate::archive::{ImportedPackage, read_package};
use crate::errors::{ImportError, PackageError};
use crate::events::{
    PackageRefreshFailed, PackageRefreshRequested, PackageRefreshed, PackageRemoved, PackageSkillUpdated,
    PackageUpdateFound,
};
use crate::github::GithubSource;
use crate::models::SkillPackage;
use crate::queries;
use crate::schema::{LibraryDetail, PackageCreate, SkillListItem, SkillPatch};

#[derive(Service)]
pub struct PackageService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
    secrets: Dep<SecretSeal>,
    source: Dep<GithubSource>,
}

struct Checked {
    revision: String,
    update: Option<ImportedPackage>,
}

impl PackageService {
    pub async fn library(&self) -> Result<LibraryDetail> {
        let groups = self.context.skills.groups.clone();
        let shared = groups.iter().filter(|group| group.plugin.is_none()).flat_map(|group| &group.skills);
        let mut shared: Vec<_> = shared.map(|skill| skill.name.clone()).collect();
        shared.sort();

        let mut skills: HashMap<Uuid, Vec<SkillListItem>> = HashMap::new();

        for skill in queries::list_skills(&self.db).await? {
            skills.entry(skill.package_id).or_default().push(skill.into());
        }

        let packages = queries::list_packages(&self.db).await?.into_iter().map(|package| {
            let skills = skills.remove(&package.id).unwrap_or_default();
            package.detail(skills)
        });
        let packages = packages.collect();
        Ok(LibraryDetail { shared, groups, packages })
    }

    pub async fn install(&self, draft: &PackageCreate, user_id: Uuid) -> Result {
        let credential = self.seal(draft.token.as_ref())?;
        let package_id = queries::create_package(&self.db, draft, credential.as_deref())
            .await?
            .ok_or(PackageError::AlreadyInstalled)?;
        self.request(package_id, Some(user_id), None).await
    }

    pub async fn refresh(&self, package_id: Uuid, user_id: Uuid, token: Option<&SecretString>) -> Result {
        let package = self.lock(package_id).await?;
        self.request(package.id, Some(user_id), self.seal(token)?).await
    }

    pub async fn refresh_all(&self) -> Result {
        for package in queries::list_packages_for_update(&self.db).await? {
            let waiting = match package.request_id {
                Some(request_id) => self.events.get_as::<PackageRefreshRequested>(request_id).await?,
                None => None,
            };
            let user_id = waiting.and_then(|request| request.user_id);
            self.request(package.id, user_id, None).await?;
        }

        Ok(())
    }

    pub async fn synchronize(&self, request: &On<PackageRefreshRequested>, final_attempt: bool) -> Result {
        let package_id = request.package_id;
        let is_awaited = |package: &SkillPackage| package.request_id == Some(request.id());
        let package = queries::find_package(&self.db, package_id).await?;
        let Some(package) = package.filter(is_awaited) else { return Ok(()) };

        let checked = match self.check(&package, request.user_id).await {
            Err(error @ ImportError::Unavailable(_)) if !final_attempt => return Err(error.into()),
            checked => checked,
        };

        let package = queries::find_package_for_update(&self.db, package_id).await?;
        let Some(package) = package.filter(is_awaited) else { return Ok(()) };

        match checked {
            Ok(checked) => self.record(package, checked, request.user_id).await,
            Err(error) => {
                let reason = error.to_string();
                queries::update_check(&self.db, package_id, utc_now(), None, Some(&reason)).await?;
                self.events.emit(PackageRefreshFailed { package_id }).await?;
                Ok(())
            }
        }
    }

    pub async fn toggle(
        &self,
        package_id: Uuid,
        name: &SkillName,
        patch: &SkillPatch,
        user_id: Uuid,
    ) -> Result {
        let package = self.lock(package_id).await?;
        let skill = queries::find_skill(&self.db, package_id, name).await?;
        let skill = skill
            .filter(|_| package.revision.as_ref() == Some(&patch.revision))
            .ok_or(PackageError::Changed)?;

        if skill.enabled == patch.enabled {
            return Ok(());
        }

        if patch.enabled && self.context.skills.names.contains(&skill.name) {
            return Err(PackageError::Reserved.into());
        }

        let updated = queries::update_skill(&self.db, package_id, name, patch.enabled).await;
        updated.map_err(|error| if is_taken(&error) { PackageError::Taken.into() } else { error })?;

        let updated = PackageSkillUpdated { package_id, user_id, name: skill.name, enabled: patch.enabled };
        self.events.emit(updated).await?;
        Ok(())
    }

    pub async fn remove(&self, package_id: Uuid, user_id: Uuid) -> Result {
        if !queries::delete_package(&self.db, package_id).await? {
            return Err(PackageError::NotFound.into());
        }

        self.events.emit(PackageRemoved { package_id, user_id }).await?;
        Ok(())
    }

    async fn lock(&self, package_id: Uuid) -> Result<SkillPackage> {
        let package = queries::find_package_for_update(&self.db, package_id).await?;
        Ok(package.ok_or(PackageError::NotFound)?)
    }

    fn seal(&self, token: Option<&SecretString>) -> Result<Option<String>> {
        token.map(|token| self.secrets.seal(token.expose_secret())).transpose()
    }

    async fn request(&self, package_id: Uuid, user_id: Option<Uuid>, credential: Option<String>) -> Result {
        let request = self.events.emit(PackageRefreshRequested { package_id, user_id }).await?;
        queries::update_request(&self.db, package_id, request.id, credential.as_deref()).await
    }

    async fn check(&self, package: &SkillPackage, user_id: Option<Uuid>) -> Result<Checked, ImportError> {
        let token = package.credential.as_ref().map(|credential| self.secrets.open(credential)).transpose();
        let token = token.map_err(|_| {
            ImportError::Refused("The stored GitHub token could not be opened. Replace it and try again.")
        })?;
        let waiting = package.installs_for(user_id) && package.available_revision.is_some();

        let head = self.source.head(&package.repository, token.as_deref(), package.releases_only).await?;

        if !waiting && package.has_seen(&head) {
            return Ok(Checked { revision: head.revision, update: None });
        }

        let archive = self.source.archive(&package.repository, &head.revision, token.as_deref()).await?;
        let mut imported = read_package(archive, package.directory.clone()).await?;
        imported.version = head.tag.or(imported.version);

        if package.name.as_ref().is_some_and(|name| *name != imported.name) {
            let reason = "The plugin name has changed. Review the source before reinstalling.";
            return Err(ImportError::Refused(reason));
        }

        if package.version.is_some() && imported.version.is_none() {
            return Err(ImportError::Refused("This plugin no longer declares a version."));
        }

        let is_installed = package.version.is_some() && package.version == imported.version;
        Ok(Checked { revision: head.revision, update: (!is_installed).then_some(imported) })
    }

    async fn record(&self, package: SkillPackage, checked: Checked, user_id: Option<Uuid>) -> Result {
        let Checked { revision, update } = checked;
        queries::update_check(&self.db, package.id, utc_now(), Some(&revision), None).await?;

        let (revision, version) = match update {
            Some(imported) if package.installs_for(user_id) => {
                self.replace(package.id, &revision, &imported).await?;
                (revision, imported.version)
            }
            Some(imported) => return self.offer(package.id, revision, imported.version).await,
            None => {
                if package.available_revision.as_ref() != Some(&revision) {
                    queries::update_available(&self.db, package.id, None, None).await?;
                }

                (package.revision.unwrap_or(revision), package.version)
            }
        };

        self.events.emit(PackageRefreshed { package_id: package.id, revision, version }).await?;
        Ok(())
    }

    async fn offer(&self, package_id: Uuid, revision: String, version: Option<String>) -> Result {
        queries::update_available(&self.db, package_id, Some(&revision), version.as_deref()).await?;

        let key = format!("{}:{package_id}:{revision}", PackageUpdateFound::NAME);
        self.events.emit(PackageUpdateFound { package_id, revision, version }.keyed(key)).await?;
        Ok(())
    }

    async fn replace(&self, package_id: Uuid, revision: &str, imported: &ImportedPackage) -> Result {
        let replaced = queries::delete_skills(&self.db, package_id).await?;
        let enabled = replaced.into_iter().filter(|skill| skill.enabled).map(|skill| skill.name);
        let enabled: HashSet<_> = enabled.collect();

        for skill in &imported.skills {
            let enabled = enabled.contains(skill.name.as_str());
            queries::create_skill(&self.db, package_id, skill, enabled).await?;
        }

        queries::update_package(&self.db, package_id, revision, imported).await
    }
}

fn is_taken(error: &Error) -> bool {
    let database = error.find::<sqlx::Error>().and_then(sqlx::Error::as_database_error);
    database.is_some_and(|error| error.is_unique_violation())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;
    use tanuki_testing::{Database, Shutdown, scope, start};

    use super::*;
    use crate::SkillPackages;
    use crate::archive::ImportedSkill;

    fn check(revision: &str, content: &str) -> Checked {
        let skill = ImportedSkill {
            name: "greet".parse().unwrap(),
            description: "Greets people".to_owned(),
            files: BTreeMap::from([("SKILL.md".to_owned(), content.into())]),
        };
        let update = ImportedPackage {
            name: "manners".to_owned(),
            version: Some(revision.to_owned()),
            skills: vec![skill],
            skipped: 0,
        };
        Checked { revision: revision.to_owned(), update: Some(update) }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_newer_revision_waits_for_an_admin() {
        let database = Database::create().await;
        let running = start(&database.url, |tanuki| tanuki.plugin(SkillPackages)).await;
        let scope = scope(&running);
        let packages = scope.get::<PackageService>().await.unwrap();
        let db = scope.db();
        let draft = serde_json::from_value(json!({ "repository": "acme/skills" })).unwrap();
        let id = queries::create_package(db, &draft, None).await.unwrap().unwrap();
        let admin = Some(Uuid::now_v7());

        for (user_id, revision, installed, available) in [
            (admin, "1", "1", None),
            (None, "2", "1", Some("2")),
            (None, "3", "1", Some("3")),
            (admin, "3", "3", None),
        ] {
            let package = queries::find_package(db, id).await.unwrap().unwrap();
            packages.record(package, check(revision, revision), user_id).await.unwrap();

            let package = queries::find_package(db, id).await.unwrap().unwrap();
            assert_eq!(package.revision.as_deref(), Some(installed));
            assert_eq!(package.available_revision.as_deref(), available);

            let key = format!("{}:{id}:{revision}", PackageUpdateFound::NAME);
            let found = running.log().find(db, &key).await.unwrap();
            assert_eq!(found.is_some(), revision != "1");
        }

        drop((packages, scope));
        running.stop(Shutdown::Drained).await;
    }
}
