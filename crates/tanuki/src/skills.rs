use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use bytes::Bytes;
use include_dir::Dir;
use regex::Regex;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use crate::error::{Failure, Result};
use crate::plugin::Plugin;
use crate::schema::skill::{SkillGroup, SkillScope, SkillSummary};

pub const SKILL_FILE: &str = "SKILL.md";
pub const FILE_LIMIT: usize = 5 * MEBIBYTE;
pub const SKILL_LIMIT: usize = 10 * MEBIBYTE;
pub const FILE_COUNT: usize = 100;
const NAME_LENGTH: usize = 64;
const PATH_LENGTH: usize = 255;
const MEBIBYTE: usize = 1024 * 1024;

static PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^[^\x00-\x1f\x7f\\:*?"<>|]+$"#).expect("a valid pattern"));

#[derive(Debug, thiserror::Error, Failure)]
pub enum SkillError {
    #[error("the skill directories can't be used: {reason}")]
    #[failure(name = "SkillLibraryError")]
    Library { reason: String },
    #[error("two skills are named {name:?}")]
    #[failure(name = "DuplicateSkillError")]
    Duplicate { name: String },
    #[error("SKILL.md isn't valid: {reason}")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "SkillManifestError")]
    Manifest { reason: String },
    #[error("'{path}' isn't a valid skill file path; use a relative path such as references/guide.md")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "SkillPathError")]
    Path { path: String },
    #[error("{reason}")]
    #[failure(status = PAYLOAD_TOO_LARGE, name = "SkillTooLargeError")]
    TooLarge { reason: String },
}

impl SkillError {
    pub fn too_large(reason: impl Into<String>) -> Self {
        Self::TooLarge { reason: reason.into() }
    }
}

#[derive(Clone, Debug)]
pub enum SkillSource {
    Embedded(&'static Dir<'static>),
    Folder(PathBuf),
}

#[derive(Clone, Debug)]
pub struct SkillDirectory {
    pub source: SkillSource,
    pub scope: SkillScope,
}

impl SkillDirectory {
    pub fn embedded(directory: &'static Dir<'static>) -> Self {
        Self { source: SkillSource::Embedded(directory), scope: SkillScope::All }
    }

    pub fn folder(path: impl Into<PathBuf>) -> Self {
        Self { source: SkillSource::Folder(path.into()), scope: SkillScope::All }
    }

    pub fn connected(self) -> Self {
        Self { scope: SkillScope::Connected, ..self }
    }

    pub async fn load(&self) -> Result<SkillLibrary> {
        let files = match &self.source {
            SkillSource::Embedded(directory) => embedded(directory),
            SkillSource::Folder(folder) => read_folder(folder.clone()).await?,
        };

        if files.contains_key(SKILL_FILE) {
            let reason = "a skill was given; pass the folder that holds skill folders".to_owned();
            return Err(SkillError::Library { reason }.into());
        }

        Ok(SkillLibrary::new(files))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillLibrary {
    pub identity: String,
    pub files: Arc<BTreeMap<String, Bytes>>,
}

impl SkillLibrary {
    pub fn new(files: BTreeMap<String, Bytes>) -> Self {
        let mut digest = Sha256::new();

        for (path, content) in &files {
            digest.update((path.len() as u64).to_be_bytes());
            digest.update(path);
            digest.update((content.len() as u64).to_be_bytes());
            digest.update(content);
        }

        Self { identity: hex::encode(digest.finalize()), files: Arc::new(files) }
    }

    pub fn summaries(&self) -> Result<Vec<SkillSummary>> {
        let manifests = self.files.iter().filter_map(|(path, content)| {
            let name = path.strip_suffix(SKILL_FILE)?.strip_suffix('/')?;
            (!name.contains('/')).then_some((name, content))
        });

        manifests
            .map(|(name, content)| {
                let description = describe(name, content)
                    .map_err(|error| SkillError::Library { reason: format!("{name}: {error}") })?;
                Ok(SkillSummary { name: name.to_owned(), description })
            })
            .collect()
    }
}

fn embedded(directory: &'static Dir<'static>) -> BTreeMap<String, Bytes> {
    let mut found = BTreeMap::new();
    let mut folders = vec![directory];

    while let Some(folder) = folders.pop() {
        folders.extend(folder.dirs());

        for file in folder.files() {
            if let Some(path) = file.path().to_str() {
                found.insert(path.to_owned(), Bytes::from_static(file.contents()));
            }
        }
    }

    found
}

async fn read_folder(root: PathBuf) -> Result<BTreeMap<String, Bytes>> {
    let unusable = |path: &Path| SkillError::Library {
        reason: format!("{} doesn't exist or isn't a folder", path.display()),
    };
    let mut found = BTreeMap::new();
    let mut folders = vec![root.clone()];

    while let Some(folder) = folders.pop() {
        let mut entries = tokio::fs::read_dir(&folder).await.map_err(|_| unusable(&folder))?;

        while let Some(entry) = entries.next_entry().await? {
            let (path, kind) = (entry.path(), entry.file_type().await?);

            if kind.is_symlink() {
                continue;
            }

            if kind.is_dir() {
                folders.push(path);
            } else if let Some(name) = path.strip_prefix(&root).ok().and_then(Path::to_str) {
                found.insert(name.to_owned(), tokio::fs::read(&path).await?.into());
            }
        }
    }

    Ok(found)
}

#[derive(Deserialize)]
struct Manifest {
    name: Option<String>,
    description: String,
    when_to_use: Option<String>,
}

pub fn read_document<T: DeserializeOwned>(document: &[u8]) -> Result<(T, String), String> {
    let missing = "missing YAML front matter";
    let text = std::str::from_utf8(document).map_err(|_| "expected UTF-8 text")?;
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let front = text.strip_prefix("---\n").ok_or(missing)?;
    let (front, body) = front
        .split_once("\n---\n")
        .or_else(|| front.strip_suffix("\n---").map(|front| (front, "")))
        .ok_or(missing)?;

    let read = serde_norway::from_str(front).map_err(|error| error.to_string())?;
    Ok((read, body.to_owned()))
}

pub fn describe(name: &str, manifest: &[u8]) -> Result<String> {
    let invalid = |reason: &str| SkillError::Manifest { reason: reason.to_owned() };
    let (read, _): (Manifest, _) =
        read_document(manifest).map_err(|reason| SkillError::Manifest { reason })?;

    if read.name.as_deref().is_some_and(|declared| declared.trim() != name) {
        return Err(invalid("the name must match the skill directory").into());
    }

    let valid = name.len() <= NAME_LENGTH
        && name.split('-').all(|part| {
            !part.is_empty() && part.chars().all(|letter| letter.is_alphanumeric() && !letter.is_uppercase())
        });

    if !valid {
        return Err(invalid("invalid skill name").into());
    }

    let description = read.description.trim();

    if description.is_empty() {
        return Err(invalid("description can't be empty").into());
    }

    if description.contains('\0') {
        return Err(invalid("its description contains a NUL character").into());
    }

    Ok(match read.when_to_use.as_deref().map(str::trim).filter(|when| !when.is_empty()) {
        Some(when) => format!("{description} {when}"),
        None => description.to_owned(),
    })
}

pub fn check_path(path: &str) -> Result<(), SkillError> {
    let valid = path.chars().count() <= PATH_LENGTH
        && PATH.is_match(path)
        && path.split('/').all(|part| !matches!(part, "" | "." | "..") && part == part.trim());

    if valid { Ok(()) } else { Err(SkillError::Path { path: path.to_owned() }) }
}

pub fn check_sizes(files: &BTreeMap<&str, usize>) -> Result<(), SkillError> {
    for path in files.keys() {
        let mut folders = path.match_indices('/').map(|(end, _)| &path[..end]);

        if folders.any(|folder| files.contains_key(folder)) {
            return Err(SkillError::Path { path: (*path).to_owned() });
        }
    }

    if files.len() > FILE_COUNT {
        return Err(SkillError::too_large(format!("a skill holds at most {FILE_COUNT} files")));
    }

    if let Some((path, _)) = files.iter().find(|(_, size)| **size > FILE_LIMIT) {
        return Err(SkillError::too_large(format!("'{path}' is larger than {FILE_LIMIT} bytes")));
    }

    if files.values().sum::<usize>() > SKILL_LIMIT {
        return Err(SkillError::too_large(format!("a skill holds at most {SKILL_LIMIT} bytes")));
    }

    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct GlobalSkills {
    pub shared: Vec<SkillLibrary>,
    pub connected: HashMap<String, Vec<SkillLibrary>>,
    pub names: BTreeSet<String>,
    pub groups: Vec<SkillGroup>,
}

impl GlobalSkills {
    pub async fn load(directories: &[SkillDirectory], plugins: &[Arc<dyn Plugin>]) -> Result<Self> {
        let mut loaded = Self::default();
        let mut taken = HashSet::new();
        let offered = plugins.iter().flat_map(|plugin| {
            plugin.skills().into_iter().map(|directory| (Some(plugin.name().to_owned()), directory))
        });

        for (plugin, directory) in directories.iter().cloned().map(|found| (None, found)).chain(offered) {
            let library = directory.load().await?;
            let summaries = library.summaries()?;

            for skill in &summaries {
                if !taken.insert(skill.name.clone()) {
                    return Err(SkillError::Duplicate { name: skill.name.clone() }.into());
                }
            }

            match (directory.scope, &plugin) {
                (SkillScope::Connected, Some(plugin)) => {
                    loaded.connected.entry(plugin.clone()).or_default().push(library);
                }
                _ => {
                    loaded.names.extend(summaries.iter().map(|skill| skill.name.clone()));
                    loaded.shared.push(library);
                }
            }

            if !summaries.is_empty() {
                loaded.group(plugin, directory.scope, summaries);
            }
        }

        Ok(loaded)
    }

    pub fn available(&self, connected: &HashSet<String>) -> Vec<SkillGroup> {
        let offered = |group: &&SkillGroup| {
            group.scope == SkillScope::All
                || group.plugin.as_ref().is_some_and(|plugin| connected.contains(plugin))
        };
        self.groups.iter().filter(offered).cloned().collect()
    }

    fn group(&mut self, plugin: Option<String>, scope: SkillScope, skills: Vec<SkillSummary>) {
        match self.groups.iter_mut().find(|group| group.plugin == plugin && group.scope == scope) {
            Some(group) => group.skills.extend(skills),
            None => self.groups.push(SkillGroup { plugin, title: None, scope, skills }),
        }
    }
}
