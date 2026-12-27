use std::collections::{BTreeMap, HashSet};

use bytes::Bytes;
use tanuki::prelude::*;
use tanuki::schema::skill::{BotSkillFileExportDetail, NewFile, SkillFileVersion, SkillGroup};
use tanuki::services::WorkspaceFiles;
use tanuki::skills::{FILE_LIMIT, SKILL_FILE, SkillLibrary, check_path, check_sizes, describe};

use crate::models::{Skill, SkillContent};
use crate::queries::{bot as bots, connection as connections, skill as queries};
use crate::services::bot::BotError;
use crate::skill_files::read_archive;

#[derive(Debug, thiserror::Error, Failure)]
pub enum BotSkillError {
    #[error("This file has changed or was removed. Copy your edits before reopening it.")]
    #[failure(status = CONFLICT, name = "SkillFileConflictError")]
    Conflict,
    #[error("this bot has no skill named '{name}'")]
    #[failure(status = NOT_FOUND, name = "SkillNotFoundError")]
    NotFound { name: String },
    #[error("skill '{name}' has no file '{path}'")]
    #[failure(status = NOT_FOUND, name = "SkillFileNotFoundError")]
    FileNotFound { name: String, path: String },
    #[error("'{name}' is the name of a skill every bot has; pick another name")]
    #[failure(status = CONFLICT, name = "SkillNameTakenError")]
    NameTaken { name: String },
    #[error("skill '{name}' needs a SKILL.md before any other file")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "SkillFileRequiredError")]
    ManifestRequired { name: String },
    #[error("SKILL.md can't be deleted on its own; delete skill '{name}' instead")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "SkillManifestDeleteError")]
    ManifestDelete { name: String },
    #[error("'{path}' in skill '{name}' isn't UTF-8 text; copy it to the workspace to work with it")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "SkillFileBinaryError")]
    Binary { name: String, path: String },
}

#[derive(Service)]
pub struct BotSkillService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
}

impl BotSkillService {
    pub async fn inherited(&self, bot: &Bot) -> Result<Vec<SkillGroup>> {
        let connected: HashSet<_> =
            connections::list_bot_plugins(&self.db, bot.id).await?.into_iter().collect();
        let mut groups = self.context.skills.available(&connected);
        let mut seen: HashSet<_> =
            groups.iter().flat_map(|group| &group.skills).map(|skill| skill.name.clone()).collect();
        let scope = super::open_scope(&self.context, &self.events);

        for plugin in self.context.registry.plugins() {
            let Some(provider) = plugin.skill_provider() else { continue };

            if plugin.integration().is_some() && !connected.contains(plugin.name()) {
                continue;
            }

            for mut group in provider.skill_groups(&scope, bot).await? {
                group.skills.retain(|skill| !seen.contains(&skill.name));

                if !group.skills.is_empty() {
                    seen.extend(group.skills.iter().map(|skill| skill.name.clone()));
                    groups.push(group);
                }
            }
        }

        Ok(groups)
    }

    pub async fn list(&self, bot: &Bot) -> Result<Vec<Skill>> {
        queries::list_skills(&self.db, bot.id).await
    }

    pub async fn get(&self, bot: &Bot, name: &str) -> Result<Skill> {
        let found = queries::find_skill(&self.db, bot.id, name).await?;
        Ok(found.ok_or_else(|| BotSkillError::NotFound { name: name.to_owned() })?)
    }

    pub async fn read_file(&self, bot: &Bot, name: &str, path: &str) -> Result<SkillContent> {
        check_path(path)?;
        let skill = self.get(bot, name).await?;
        let found = queries::find_skill_content(&self.db, skill.id, path).await?;
        Ok(found.ok_or_else(|| missing_file(name, path))?)
    }

    pub async fn write_file(
        &self,
        bot: &Bot,
        name: &str,
        path: &str,
        content: &[u8],
        user_id: Option<Uuid>,
        expected: Option<SkillFileVersion>,
    ) -> Result<Skill> {
        self.require_free_name(name)?;
        check_path(path)?;
        let description = if path == SKILL_FILE { Some(describe(name, content)?) } else { None };
        self.lock(bot).await?;

        let held = queries::find_skill(&self.db, bot.id, name).await?;
        let file = held.as_ref().and_then(|skill| skill.file(path));
        let current =
            file.map_or(SkillFileVersion::New(NewFile::New), |file| SkillFileVersion::Known(file.updated_at));

        if expected.is_some_and(|expected| expected != current) {
            return Err(BotSkillError::Conflict.into());
        }

        let mut sizes: BTreeMap<_, _> = held
            .iter()
            .flat_map(|skill| skill.files.iter())
            .map(|file| (file.path.as_str(), usize::try_from(file.size).unwrap_or_default()))
            .collect();
        sizes.insert(path, content.len());

        let skill_id = match (&held, description) {
            (None, None) => return Err(BotSkillError::ManifestRequired { name: name.to_owned() }.into()),
            (None, Some(description)) => {
                check_sizes(&sizes)?;
                queries::create_skill(&self.db, bot.id, name, &description, user_id).await?
            }
            (Some(skill), description) => {
                check_sizes(&sizes)?;
                let description = description.as_ref().unwrap_or(&skill.description);
                queries::update_skill(&self.db, skill.id, description, user_id).await?;
                skill.id
            }
        };
        queries::update_skill_file(&self.db, skill_id, path, content).await?;

        self.announce(bot, name, vec![path.to_owned()], false, user_id).await?;
        self.get(bot, name).await
    }

    pub async fn import_file(
        &self,
        bot: &Bot,
        name: &str,
        path: &str,
        workspace: &dyn WorkspaceFiles,
        source: &str,
        user_id: Option<Uuid>,
    ) -> Result<Skill> {
        let content = workspace.read(source, FILE_LIMIT).await?;
        self.write_file(bot, name, path, &content, user_id, None).await
    }

    pub async fn export_file(
        &self,
        bot: &Bot,
        name: &str,
        path: &str,
        workspace: &dyn WorkspaceFiles,
        destination: Option<String>,
    ) -> Result<BotSkillFileExportDetail> {
        let file = self.read_file(bot, name, path).await?;
        let file_name = path.rsplit('/').next().unwrap_or(path);
        let destination =
            destination.filter(|chosen| !chosen.is_empty()).unwrap_or_else(|| file_name.to_owned());
        workspace.write(&destination, file.content.into()).await?;

        Ok(BotSkillFileExportDetail {
            skill: name.to_owned(),
            path: path.to_owned(),
            destination,
            size: file.size,
        })
    }

    pub async fn delete_file(
        &self,
        bot: &Bot,
        name: &str,
        path: &str,
        user_id: Option<Uuid>,
    ) -> Result<Skill> {
        check_path(path)?;

        if path == SKILL_FILE {
            return Err(BotSkillError::ManifestDelete { name: name.to_owned() }.into());
        }

        self.lock(bot).await?;
        let skill = self.get(bot, name).await?;
        skill.file(path).ok_or_else(|| missing_file(name, path))?;

        queries::delete_skill_file(&self.db, skill.id, path).await?;
        queries::update_skill(&self.db, skill.id, &skill.description, user_id).await?;
        self.announce(bot, name, vec![path.to_owned()], false, user_id).await?;
        self.get(bot, name).await
    }

    pub async fn replace(
        &self,
        bot: &Bot,
        name: &str,
        archive: Bytes,
        user_id: Option<Uuid>,
    ) -> Result<Skill> {
        self.require_free_name(name)?;
        self.replace_files(bot, name, read_archive(archive).await?, user_id).await
    }

    pub async fn replace_files(
        &self,
        bot: &Bot,
        name: &str,
        files: BTreeMap<String, Vec<u8>>,
        user_id: Option<Uuid>,
    ) -> Result<Skill> {
        self.require_free_name(name)?;
        let manifest =
            files.get(SKILL_FILE).ok_or_else(|| BotSkillError::ManifestRequired { name: name.to_owned() })?;
        let description = describe(name, manifest)?;
        self.lock(bot).await?;

        let skill_id = match queries::find_skill(&self.db, bot.id, name).await? {
            None => queries::create_skill(&self.db, bot.id, name, &description, user_id).await?,
            Some(skill) => {
                queries::delete_skill_files(&self.db, skill.id).await?;
                queries::update_skill(&self.db, skill.id, &description, user_id).await?;
                skill.id
            }
        };

        for (path, content) in &files {
            queries::update_skill_file(&self.db, skill_id, path, content).await?;
        }

        self.announce(bot, name, files.into_keys().collect(), true, user_id).await?;
        self.get(bot, name).await
    }

    pub async fn delete(&self, bot: &Bot, name: &str, user_id: Option<Uuid>) -> Result {
        self.lock(bot).await?;
        let skill = self.get(bot, name).await?;
        queries::delete_skill(&self.db, skill.id).await?;

        let deleted = BotSkillDeleted { bot_id: bot.id, skill: name.to_owned(), deleted_by: user_id };
        self.events.emit(deleted).await?;
        Ok(())
    }

    pub async fn library(&self, bot: &Bot) -> Result<Option<SkillLibrary>> {
        let reserved = &self.context.skills.names;
        let files: BTreeMap<_, _> = queries::list_skill_contents(&self.db, bot.id)
            .await?
            .into_iter()
            .filter(|file| !reserved.contains(&file.skill))
            .map(|file| (format!("{}/{}", file.skill, file.path), Bytes::from(file.content)))
            .collect();

        Ok((!files.is_empty()).then(|| SkillLibrary::new(files)))
    }

    fn require_free_name(&self, name: &str) -> Result {
        if self.context.skills.names.contains(name) {
            return Err(BotSkillError::NameTaken { name: name.to_owned() }.into());
        }

        Ok(())
    }

    async fn lock(&self, bot: &Bot) -> Result {
        if !bots::exists_bot_for_update(&self.db, bot.id).await? {
            return Err(BotError::NotFound { name: bot.name.clone() }.into());
        }

        Ok(())
    }

    async fn announce(
        &self,
        bot: &Bot,
        name: &str,
        paths: Vec<String>,
        replaced: bool,
        updated_by: Option<Uuid>,
    ) -> Result {
        let updated = BotSkillUpdated { bot_id: bot.id, skill: name.to_owned(), paths, replaced, updated_by };
        self.events.emit(updated).await?;
        Ok(())
    }
}

fn missing_file(name: &str, path: &str) -> BotSkillError {
    BotSkillError::FileNotFound { name: name.to_owned(), path: path.to_owned() }
}

pub fn read_text(name: &str, path: &str, content: Vec<u8>) -> Result<String, BotSkillError> {
    String::from_utf8(content)
        .map_err(|_| BotSkillError::Binary { name: name.to_owned(), path: path.to_owned() })
}

pub fn require_text(name: &str, path: &str, text: &str) -> Result<(), BotSkillError> {
    if text.contains('\0') {
        return Err(BotSkillError::Binary { name: name.to_owned(), path: path.to_owned() });
    }

    Ok(())
}
