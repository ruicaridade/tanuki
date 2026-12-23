use std::io;

use base64::prelude::{BASE64_STANDARD, Engine};
use uuid::Uuid;

use super::frame::quoted;
use super::sandbox::Sandbox;
use crate::files::FileError;

const CHUNK: usize = 48 * 1024;
const MISSING: i32 = 44;
const NOT_A_FILE: i32 = 45;

pub struct Content {
    pub size: u64,
    pub bytes: Vec<u8>,
}

impl Sandbox {
    pub async fn read_file(&self, path: &str, limit: u64) -> Result<Content, FileError> {
        let output = self
            .script(&format!(
                "p={}; [ -f \"$p\" ] || {{ [ -e \"$p\" ] && exit {NOT_A_FILE}; exit {MISSING}; }}; \
                 wc -c < \"$p\" && head -c {limit} -- \"$p\"",
                quoted(path)
            ))
            .await?;

        let (size, bytes) = first_line(&output).ok_or(FileError::Failed)?;
        Ok(Content {
            size: size.trim().parse().map_err(|_| FileError::Failed)?,
            bytes: bytes.to_vec(),
        })
    }

    pub async fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), FileError> {
        let partial = format!("\"${{TMPDIR:-/tmp}}/tanuki-{}\"", Uuid::now_v7().simple());

        self.script(&format!(": > {partial}")).await?;
        for chunk in bytes.chunks(CHUNK) {
            let encoded = BASE64_STANDARD.encode(chunk);
            self.script(&format!("printf %s {encoded} | base64 -d >> {partial}"))
                .await?;
        }

        self.script(&format!(
            "p={}; [ -e \"$p\" ] && [ ! -f \"$p\" ] && {{ rm -f {partial}; exit {NOT_A_FILE}; }}; \
             mkdir -p -- \"$(dirname -- \"$p\")\" && cat {partial} > \"$p\"; code=$?; \
             rm -f {partial}; exit $code",
            quoted(path)
        ))
        .await?;
        Ok(())
    }

    pub async fn script(&self, script: &str) -> Result<Vec<u8>, FileError> {
        let output = self.run(script, None).await.map_err(io::Error::other)?;

        match output.code {
            0 => Ok(output.stdout),
            MISSING => Err(FileError::Missing),
            NOT_A_FILE => Err(FileError::NotAFile),
            _ => {
                let reason = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                Err(FileError::Io(io::Error::other(reason)))
            }
        }
    }
}

pub fn first_line(output: &[u8]) -> Option<(&str, &[u8])> {
    let end = output.iter().position(|byte| *byte == b'\n')?;

    Some((str::from_utf8(&output[..end]).ok()?, &output[end + 1..]))
}
