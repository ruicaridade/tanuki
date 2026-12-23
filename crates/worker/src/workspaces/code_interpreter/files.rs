use async_trait::async_trait;
use bytes::Bytes;

use super::frame::quoted;
use super::sandbox::Sandbox;
use crate::files::{FileError, WorkspaceFiles};

pub struct SandboxFiles(pub Sandbox);

impl SandboxFiles {
    async fn contained(&self, path: &str) -> Result<String, FileError> {
        let output = self
            .0
            .script(&format!("readlink -m -- . {}", quoted(path)))
            .await?;
        let resolved = String::from_utf8(output).map_err(|_| FileError::Outside)?;

        let (root, target) = resolved
            .trim_end_matches('\n')
            .split_once('\n')
            .ok_or(FileError::Outside)?;
        if !target.starts_with(&format!("{root}/")) {
            return Err(FileError::Outside);
        }

        Ok(target.to_owned())
    }
}

#[async_trait]
impl WorkspaceFiles for SandboxFiles {
    async fn read(&self, path: &str, limit: usize) -> Result<Bytes, FileError> {
        let target = self.contained(path).await?;
        let content = self.0.read_file(&target, limit as u64).await?;

        if content.size > limit as u64 {
            return Err(FileError::TooLarge(limit));
        }
        Ok(content.bytes.into())
    }

    async fn write(&self, path: &str, content: Bytes) -> Result<(), FileError> {
        let target = self.contained(path).await?;

        self.0.write_file(&target, &content).await
    }

    async fn exists(&self, path: &str) -> Result<bool, FileError> {
        let target = self.contained(path).await?;
        let script = format!("[ -e {} ] && echo yes || echo no", quoted(&target));

        Ok(self.0.script(&script).await?.starts_with(b"yes"))
    }
}
