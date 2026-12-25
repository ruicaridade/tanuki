use std::collections::{BTreeMap, BTreeSet};

use base64::prelude::{BASE64_STANDARD, Engine};
use bytes::Bytes;
use serde_json::json;
use sha2::{Digest, Sha256};
use tanuki_protocol::COMPUTER_SKILLS;
use thiserror::Error;

pub const PLUGIN: &str = "tanuki";

#[derive(Debug, Error)]
pub enum SkillError {
    #[error("`{0}` isn't a valid skill path")]
    Path(String),
    #[error("the skill file `{0}` isn't valid base64")]
    Encoding(String),
    #[error("the skills can't be packed: {0}")]
    Packing(#[from] serde_json::Error),
}

pub struct SkillBundle {
    pub names: BTreeSet<String>,
    pub digest: String,
    pub content: Bytes,
}

impl SkillBundle {
    pub fn pack(files: &BTreeMap<String, String>) -> Result<Option<Self>, SkillError> {
        if files.is_empty() {
            return Ok(None);
        }

        let mut names = BTreeSet::new();
        let mut packed = BTreeMap::new();
        for (path, content) in files {
            let (name, _) = path.split_once('/').ok_or_else(|| SkillError::Path(path.clone()))?;
            names.insert(name.to_owned());
            packed.insert(format!("skills/{path}"), content.clone());
        }

        let manifest = BASE64_STANDARD.encode(json!({"name": PLUGIN}).to_string());
        packed.insert(".claude-plugin/plugin.json".to_owned(), manifest);
        let content = serde_json::to_vec(&packed)?;

        Ok(Some(Self { names, digest: hex::encode(Sha256::digest(&content)), content: content.into() }))
    }

    pub fn folder(&self) -> String {
        format!("{COMPUTER_SKILLS}/{}", self.digest)
    }

    pub fn root(&self) -> String {
        format!("{}/skills", self.folder())
    }
}
