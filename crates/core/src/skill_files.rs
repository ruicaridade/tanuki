use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::sync::LazyLock;

use bytes::Bytes;
use regex::Regex;
use tanuki::prelude::*;
use tanuki::skills::SKILL_FILE;
use zip::ZipArchive;

const MEBIBYTE: usize = 1024 * 1024;
pub const FILE_LIMIT: usize = 5 * MEBIBYTE;
const SKILL_LIMIT: usize = 10 * MEBIBYTE;
pub const ARCHIVE_LIMIT: usize = SKILL_LIMIT + MEBIBYTE;
const FILE_COUNT: usize = 100;
const PATH_LENGTH: usize = 255;

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

static PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^[^\x00-\x1f\x7f\\:*?"<>|]+$"#).expect("a valid pattern"));

#[derive(Debug, thiserror::Error, Failure)]
pub enum SkillFileError {
    #[error("'{path}' isn't a valid skill file path; use a relative path such as references/guide.md")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "SkillPathError")]
    Path { path: String },
    #[error("{reason}")]
    #[failure(status = PAYLOAD_TOO_LARGE, name = "SkillTooLargeError")]
    TooLarge { reason: String },
    #[error("the skill archive can't be used: {reason}")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "SkillArchiveError")]
    Archive { reason: String },
}

impl SkillFileError {
    pub fn too_large(reason: impl Into<String>) -> Self {
        Self::TooLarge { reason: reason.into() }
    }

    fn archive(reason: impl Into<String>) -> Self {
        Self::Archive { reason: reason.into() }
    }
}

pub fn check_path(path: &str) -> Result<(), SkillFileError> {
    let valid = path.chars().count() <= PATH_LENGTH
        && PATH.is_match(path)
        && path.split('/').all(|part| !matches!(part, "" | "." | "..") && part == part.trim());

    if valid { Ok(()) } else { Err(SkillFileError::Path { path: path.to_owned() }) }
}

pub fn check_sizes(files: &BTreeMap<&str, usize>) -> Result<(), SkillFileError> {
    for path in files.keys() {
        let mut folders = path.match_indices('/').map(|(end, _)| &path[..end]);

        if folders.any(|folder| files.contains_key(folder)) {
            return Err(SkillFileError::Path { path: (*path).to_owned() });
        }
    }

    if files.len() > FILE_COUNT {
        return Err(too_many_files());
    }

    if let Some((path, _)) = files.iter().find(|(_, size)| **size > FILE_LIMIT) {
        return Err(SkillFileError::too_large(format!("'{path}' is larger than {FILE_LIMIT} bytes")));
    }

    if files.values().sum::<usize>() > SKILL_LIMIT {
        return Err(SkillFileError::too_large(format!("a skill holds at most {SKILL_LIMIT} bytes")));
    }

    Ok(())
}

pub async fn read_archive(archive: Bytes) -> Result<BTreeMap<String, Vec<u8>>> {
    Ok(tokio::task::spawn_blocking(move || unpack(&archive)).await??)
}

fn unpack(archive: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, SkillFileError> {
    let mut opened =
        ZipArchive::new(Cursor::new(archive)).map_err(|_| SkillFileError::archive("it isn't a zip file"))?;

    if opened.has_duplicate_names() {
        return Err(SkillFileError::archive("two of its files have the same name"));
    }

    let mut files = BTreeMap::new();
    let mut total = 0;

    for (index, name) in list_files(&opened)? {
        let limit = FILE_LIMIT.min(SKILL_LIMIT - total);
        let content = read_file(&mut opened, index, &name, limit)?;
        total += content.len();
        files.insert(name, content);
    }

    let files = unwrap(files);
    check_sizes(&files.iter().map(|(path, content)| (path.as_str(), content.len())).collect())?;
    Ok(files)
}

fn list_files(archive: &Archive<'_>) -> Result<Vec<(usize, String)>, SkillFileError> {
    let mut files = Vec::new();
    let mut entries = 0;

    for index in 0..archive.len() {
        let unreadable = |error| SkillFileError::archive(format!("it can't be read: {error}"));
        let entry = archive.by_index_data(index).map_err(unreadable)?;
        let name = entry.name().map_err(unreadable)?.into_owned();

        if is_ignored(&name) {
            continue;
        }

        entries += 1;

        if entries > FILE_COUNT * 2 {
            return Err(too_many_files());
        }

        if entry.is_symlink() {
            return Err(SkillFileError::archive(format!("'{name}' is a symbolic link")));
        }

        if entry.encrypted() {
            return Err(SkillFileError::archive(format!("'{name}' is encrypted")));
        }

        if !entry.is_dir() {
            check_path(&name)?;
            files.push((index, name));
        }
    }

    Ok(files)
}

fn read_file(
    archive: &mut Archive<'_>,
    index: usize,
    name: &str,
    limit: usize,
) -> Result<Vec<u8>, SkillFileError> {
    let unreadable =
        |error: &dyn std::error::Error| SkillFileError::archive(format!("'{name}' can't be read: {error}"));
    let entry = archive.by_index(index).map_err(|error| unreadable(&error))?;
    let mut content = Vec::new();
    entry.take(limit as u64 + 1).read_to_end(&mut content).map_err(|error| unreadable(&error))?;

    if content.len() > limit {
        return Err(SkillFileError::too_large(format!("'{name}' makes the skill too large")));
    }

    Ok(content)
}

fn is_ignored(name: &str) -> bool {
    let mut parts = name.trim_end_matches('/').split('/');
    parts.clone().any(|part| part == "__MACOSX") || parts.next_back() == Some(".DS_Store")
}

fn unwrap(files: BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Vec<u8>> {
    let folders: BTreeSet<_> = files.keys().map(|path| path.split_once('/').map(|(top, _)| top)).collect();

    if files.contains_key(SKILL_FILE) || folders.len() != 1 || folders.contains(&None) {
        return files;
    }

    files
        .into_iter()
        .filter_map(|(path, content)| Some((path.split_once('/')?.1.to_owned(), content)))
        .collect()
}

fn too_many_files() -> SkillFileError {
    SkillFileError::too_large(format!("a skill holds at most {FILE_COUNT} files"))
}
