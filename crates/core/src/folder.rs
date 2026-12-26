use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use garde::Validate;
use tanuki::prelude::*;
use tanuki::schema::mcp::McpDeployment;
use tanuki::skills::{SKILL_FILE, SkillDirectory, check_path, check_sizes, describe};
use tokio::fs;

const SKILLS: &str = "skills";
const MCP_SERVERS: &str = "mcp.json";

#[derive(Debug, thiserror::Error, Failure)]
#[error("{} can't be used: {reason}", path.display())]
#[failure(name = "FolderError")]
struct FolderError {
    path: PathBuf,
    reason: String,
}

#[derive(Default)]
pub struct Folder {
    pub skills: Option<SkillDirectory>,
    pub mcp_servers: Vec<McpDeployment>,
}

impl Folder {
    pub async fn read(root: &Path) -> Result<Self> {
        if !fs::metadata(root).await.is_ok_and(|found| found.is_dir()) {
            return Err(unusable(root, "it isn't a folder"));
        }

        Ok(Self {
            skills: read_skills(root.join(SKILLS)).await?,
            mcp_servers: read_mcp_servers(&root.join(MCP_SERVERS)).await?,
        })
    }
}

async fn read_mcp_servers(path: &Path) -> Result<Vec<McpDeployment>> {
    let content = match fs::read(path).await {
        Ok(content) => content,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(unusable(path, error)),
    };
    let servers: Vec<McpDeployment> =
        serde_json::from_slice(&content).map_err(|error| unusable(path, error))?;

    servers.validate().map_err(|report| unusable(path, report.to_string().trim()))?;
    Ok(servers)
}

async fn read_skills(folder: PathBuf) -> Result<Option<SkillDirectory>> {
    if !fs::try_exists(&folder).await.map_err(|error| unusable(&folder, error))? {
        return Ok(None);
    }

    for (path, kind) in list(&folder).await? {
        if is_hidden(&path) {
            continue;
        }

        if kind != Kind::Folder {
            return Err(unusable(&path, "each skill is a folder with a SKILL.md"));
        }

        check_skill(&path).await?;
    }

    Ok(Some(SkillDirectory::folder(folder)))
}

async fn check_skill(skill: &Path) -> Result {
    let name = skill.file_name().unwrap_or_default().to_string_lossy();
    let manifest_path = skill.join(SKILL_FILE);
    let manifest = fs::read(&manifest_path).await.map_err(|error| unusable(&manifest_path, error))?;
    describe(&name, &manifest).map_err(|error| unusable(skill, error))?;

    let mut sizes = BTreeMap::new();
    let mut folders = vec![skill.to_owned()];

    while let Some(folder) = folders.pop() {
        for (path, kind) in list(&folder).await? {
            match kind {
                Kind::Folder => folders.push(path),
                Kind::File { size } => {
                    let relative = path.strip_prefix(skill).unwrap_or(&path).to_string_lossy().into_owned();
                    check_path(&relative).map_err(|error| unusable(&path, error))?;
                    sizes.insert(relative, size);
                }
            }
        }
    }

    check_sizes(&sizes.iter().map(|(path, size)| (path.as_str(), *size)).collect())
        .map_err(|error| unusable(skill, error))
}

#[derive(PartialEq)]
enum Kind {
    Folder,
    File { size: usize },
}

async fn list(folder: &Path) -> Result<Vec<(PathBuf, Kind)>> {
    let mut entries = fs::read_dir(folder).await.map_err(|error| unusable(folder, error))?;
    let mut found = Vec::new();

    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        let metadata = entry.metadata().await.map_err(|error| unusable(&path, error))?;

        let kind = if metadata.is_symlink() {
            return Err(unusable(&path, "it is a link; put the file itself there"));
        } else if metadata.is_dir() {
            Kind::Folder
        } else {
            fs::File::open(&path).await.map_err(|error| unusable(&path, error))?;
            Kind::File { size: usize::try_from(metadata.len()).unwrap_or(usize::MAX) }
        };
        found.push((path, kind));
    }

    Ok(found)
}

fn is_hidden(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

fn unusable(path: &Path, reason: impl ToString) -> Error {
    FolderError { path: path.to_owned(), reason: reason.to_string() }.into()
}
