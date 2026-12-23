use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};

use bytes::Bytes;
use tanuki::prelude::*;
use tanuki::skills::{FILE_COUNT, FILE_LIMIT, SKILL_FILE, SKILL_LIMIT, SkillError, check_path, check_sizes};
use zip::ZipArchive;

pub const ARCHIVE_LIMIT: usize = SKILL_LIMIT + 1024 * 1024;

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

#[derive(Debug, thiserror::Error, Failure)]
#[error("the skill archive can't be used: {reason}")]
#[failure(status = UNPROCESSABLE_ENTITY, name = "SkillArchiveError")]
struct SkillArchiveError {
    reason: String,
}

pub async fn read_archive(archive: Bytes) -> Result<BTreeMap<String, Vec<u8>>> {
    tokio::task::spawn_blocking(move || unpack(&archive)).await?
}

fn unpack(archive: &[u8]) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut opened = ZipArchive::new(Cursor::new(archive)).map_err(|_| unusable("it isn't a zip file"))?;

    if opened.has_duplicate_names() {
        return Err(unusable("two of its files have the same name"));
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

fn list_files(archive: &Archive<'_>) -> Result<Vec<(usize, String)>> {
    let mut files = Vec::new();
    let mut entries = 0;

    for index in 0..archive.len() {
        let unreadable = |error| unusable(format!("it can't be read: {error}"));
        let entry = archive.by_index_data(index).map_err(unreadable)?;
        let name = entry.name().map_err(unreadable)?.into_owned();

        if is_ignored(&name) {
            continue;
        }

        entries += 1;

        if entries > FILE_COUNT * 2 {
            return Err(too_many_files().into());
        }

        if entry.is_symlink() {
            return Err(unusable(format!("'{name}' is a symbolic link")));
        }

        if entry.encrypted() {
            return Err(unusable(format!("'{name}' is encrypted")));
        }

        if !entry.is_dir() {
            check_path(&name)?;
            files.push((index, name));
        }
    }

    Ok(files)
}

fn read_file(archive: &mut Archive<'_>, index: usize, name: &str, limit: usize) -> Result<Vec<u8>> {
    let unreadable = |error: &dyn std::error::Error| unusable(format!("'{name}' can't be read: {error}"));
    let entry = archive.by_index(index).map_err(|error| unreadable(&error))?;
    let mut content = Vec::new();
    entry.take(limit as u64 + 1).read_to_end(&mut content).map_err(|error| unreadable(&error))?;

    if content.len() > limit {
        return Err(SkillError::too_large(format!("'{name}' makes the skill too large")).into());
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

fn unusable(reason: impl Into<String>) -> Error {
    SkillArchiveError { reason: reason.into() }.into()
}

fn too_many_files() -> SkillError {
    SkillError::too_large(format!("a skill holds at most {FILE_COUNT} files"))
}
