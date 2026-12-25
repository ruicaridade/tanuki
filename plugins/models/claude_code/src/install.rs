use std::env::consts::{ARCH, OS};
use std::error::Error;
use std::fs::{File, OpenOptions, remove_file, rename};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use flate2::read::GzDecoder;
use reqwest::Client;
use sha2::{Digest, Sha512};
use tar::Archive;
use tempfile::{Builder, TempDir};
use thiserror::Error;
use tokio::fs;
use tokio::io::AsyncWriteExt;
use tokio::task::spawn_blocking;
use tracing::{info, warn};

const VERSION: &str = "2.1.358";
const LINUX_X64: Package = Package {
    platform: "linux-x64",
    integrity: "sha512-hJzq7K+oWwLZAe6VlpCAvk2WE3ZQKybzSveBE3a+9VD5ICQHkoc+J5wu1aiabJuTafMImHES9i9CQYI6LfF1KA==",
};
const LINUX_ARM64: Package = Package {
    platform: "linux-arm64",
    integrity: "sha512-Ygp6cwBQruDgABJMGuNqU9vzBke06TY2XnS6TWr+7LgQfiKSBwqrrTFmKCICdVQRZIw1+Z8OToxAMqvUq+caEg==",
};

const REGISTRY: &str = "https://registry.npmjs.org/@anthropic-ai";
const PACKED_PROGRAM: &str = "package/claude";
const FOLDER: &str = "program";
const PROGRAM: &str = "claude";
const LARGEST_DOWNLOAD: u64 = 512 * 1024 * 1024;
const CONNECTS_WITHIN: Duration = Duration::from_secs(10);
const ANSWERS_WITHIN: Duration = Duration::from_secs(60);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

#[derive(Debug, Error)]
pub enum InstallError {
    #[error(
        "there is no pinned Claude Code for {OS} on {ARCH}, so name a program in TANUKI_CLAUDE_CODE_PROGRAM"
    )]
    Unsupported,
    #[error("it couldn't be downloaded from npm: {}", root_cause(.0))]
    Unreachable(#[from] reqwest::Error),
    #[error("the download from npm isn't the pinned one, so it was thrown away")]
    Mismatch,
    #[error("its folder can't be used: {0}")]
    Unusable(#[from] io::Error),
}

struct Package {
    platform: &'static str,
    integrity: &'static str,
}

impl Package {
    fn of_this_computer() -> Option<Self> {
        match (OS, ARCH) {
            ("linux", "x86_64") => Some(LINUX_X64),
            ("linux", "aarch64") => Some(LINUX_ARM64),
            _ => None,
        }
    }

    fn url(&self) -> String {
        let name = format!("claude-code-{}", self.platform);
        format!("{REGISTRY}/{name}/-/{name}-{VERSION}.tgz")
    }
}

pub async fn install(home: &Path) -> Result<PathBuf, InstallError> {
    let package = Package::of_this_computer().ok_or(InstallError::Unsupported)?;
    let folder = home.join(FOLDER);
    let installed = folder.join(format!("{VERSION}-{}", package.platform));

    let attempt = || async { put(&package, &folder, &installed).await };
    let retries = ExponentialBuilder::default().with_max_delay(LONGEST_PAUSE).without_max_times();
    attempt
        .retry(retries)
        .notify(|error, pause| warn!(%error, ?pause, "Claude Code couldn't be installed, trying again"))
        .await?;

    Ok(installed.join(PROGRAM))
}

async fn put(package: &Package, folder: &Path, installed: &Path) -> Result<(), InstallError> {
    fs::create_dir_all(folder).await?;
    let is_installed = fs::try_exists(installed.join(PROGRAM)).await?;
    clear(folder, is_installed.then_some(installed)).await?;
    if is_installed {
        return Ok(());
    }

    info!(version = VERSION, "downloading Claude Code from npm");
    let partial = Builder::new().prefix("partial-").tempdir_in(folder)?;
    let archive = partial.path().join("package.tgz");
    download(package, &archive).await?;

    let installed = installed.to_owned();
    spawn_blocking(move || unpack(&partial, &archive, &installed)).await.map_err(io::Error::from)??;
    info!(version = VERSION, "installed Claude Code");
    Ok(())
}

async fn clear(folder: &Path, kept: Option<&Path>) -> io::Result<()> {
    let mut entries = fs::read_dir(folder).await?;
    while let Some(entry) = entries.next_entry().await? {
        if Some(entry.path().as_path()) != kept {
            fs::remove_dir_all(entry.path()).await?;
        }
    }

    Ok(())
}

async fn download(package: &Package, archive: &Path) -> Result<(), InstallError> {
    let client = Client::builder()
        .https_only(true)
        .connect_timeout(CONNECTS_WITHIN)
        .read_timeout(ANSWERS_WITHIN)
        .build()?;
    let mut response = client.get(package.url()).send().await?.error_for_status()?;
    let mut file = fs::File::create_new(archive).await?;
    let (mut hash, mut size) = (Sha512::new(), 0);

    while let Some(chunk) = response.chunk().await? {
        size += chunk.len() as u64;
        if size > LARGEST_DOWNLOAD {
            return Err(InstallError::Mismatch);
        }

        hash.update(&chunk);
        file.write_all(&chunk).await?;
    }
    file.flush().await?;

    let integrity = format!("sha512-{}", BASE64_STANDARD.encode(hash.finalize()));
    if integrity != package.integrity {
        return Err(InstallError::Mismatch);
    }
    Ok(())
}

fn unpack(partial: &TempDir, archive: &Path, installed: &Path) -> io::Result<()> {
    let mut packed = Archive::new(GzDecoder::new(File::open(archive)?));
    let mut program =
        OpenOptions::new().write(true).create_new(true).mode(0o500).open(partial.path().join(PROGRAM))?;

    for entry in packed.entries()? {
        let mut entry = entry?;
        if entry.path()? != Path::new(PACKED_PROGRAM) {
            continue;
        }

        io::copy(&mut entry, &mut program)?;
        program.sync_all()?;
        remove_file(archive)?;
        File::open(partial.path())?.sync_all()?;
        rename(partial.path(), installed)?;
        return installed.parent().map_or(Ok(()), |folder| File::open(folder)?.sync_all());
    }

    Err(io::Error::other("the package holds no program"))
}

fn root_cause(error: &reqwest::Error) -> String {
    let mut cause: &dyn Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }

    cause.to_string()
}
