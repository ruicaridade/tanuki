use std::collections::BTreeMap;

use bytes::Bytes;
use sha2::{Digest, Sha256};
use tanuki_protocol::COMPUTER_SKILLS;
use thiserror::Error;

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
    pub digest: String,
    pub content: Bytes,
}

impl SkillBundle {
    pub fn pack(files: &BTreeMap<String, String>) -> Result<Option<Self>, SkillError> {
        if files.is_empty() {
            return Ok(None);
        }

        let mut packed = BTreeMap::new();
        for (path, content) in files {
            if !path.contains('/') {
                return Err(SkillError::Path(path.clone()));
            }
            packed.insert(format!("skills/{path}"), content.clone());
        }

        let content = serde_json::to_vec(&packed)?;

        Ok(Some(Self { digest: hex::encode(Sha256::digest(&content)), content: content.into() }))
    }

    pub fn root(&self) -> String {
        format!("{COMPUTER_SKILLS}/{}/skills", self.digest)
    }
}
