use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Component, Path, PathBuf};

use base64::prelude::{BASE64_STANDARD, Engine};
use tempfile::TempDir;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SkillError {
    #[error("`{0}` isn't a valid skill path")]
    Path(String),
    #[error("the skill file `{0}` isn't valid base64")]
    Encoding(String),
    #[error("the skills couldn't be written: {0}")]
    Io(#[from] io::Error),
}

pub struct Skills {
    folder: TempDir,
    names: BTreeSet<String>,
}

impl Skills {
    pub fn materialize(files: &BTreeMap<String, String>) -> Result<Self, SkillError> {
        let folder = tempfile::Builder::new().prefix("tanuki-").tempdir()?;
        let mut skills = Self {
            folder,
            names: BTreeSet::new(),
        };
        std::fs::create_dir(skills.root())?;

        for (name, encoded) in files {
            let path = validated(name).ok_or_else(|| SkillError::Path(name.clone()))?;
            let content = BASE64_STANDARD
                .decode(encoded)
                .map_err(|_| SkillError::Encoding(name.clone()))?;

            let target = skills.root().join(path);
            std::fs::create_dir_all(target.parent().unwrap_or(&target))?;
            std::fs::write(target, content)?;

            skills.names.extend(name.split('/').next().map(str::to_owned));
        }

        Ok(skills)
    }

    pub fn folder(&self) -> &Path {
        self.folder.path()
    }

    pub fn root(&self) -> PathBuf {
        self.folder.path().join("skills")
    }

    pub fn names(&self) -> &BTreeSet<String> {
        &self.names
    }
}

fn validated(name: &str) -> Option<&Path> {
    let path = Path::new(name);
    let nested = path.components().count() > 1;
    let inside = path.components().all(|part| matches!(part, Component::Normal(_)));

    (nested && inside && !name.contains('\\')).then_some(path)
}
