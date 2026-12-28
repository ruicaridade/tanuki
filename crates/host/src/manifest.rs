use std::path::{Path, PathBuf};

use serde::Deserialize;
use tanuki_protocol::PLUGIN_MANIFEST;
use tokio::fs;

#[derive(Deserialize)]
struct Manifest {
    name: String,
    run: Vec<String>,
}

pub struct Program {
    pub folder: PathBuf,
    pub command: String,
    pub arguments: Vec<String>,
}

pub async fn find(folders: &[PathBuf], name: &str) -> Option<Program> {
    for folder in folders {
        let Ok(mut entries) = fs::read_dir(folder).await else {
            continue;
        };

        while let Ok(Some(entry)) = entries.next_entry().await {
            if let Some(program) = read(&entry.path(), name).await {
                return Some(program);
            }
        }
    }

    None
}

async fn read(folder: &Path, name: &str) -> Option<Program> {
    let content = fs::read(folder.join(PLUGIN_MANIFEST)).await.ok()?;
    let manifest: Manifest = serde_json::from_slice(&content).ok()?;
    let (command, arguments) = manifest.run.split_first()?;

    (manifest.name == name).then(|| Program {
        folder: folder.to_owned(),
        command: command.clone(),
        arguments: arguments.to_vec(),
    })
}
