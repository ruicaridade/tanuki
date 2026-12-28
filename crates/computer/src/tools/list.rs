use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tanuki_protocol::{ListArguments, MOST_LINES, MOST_OUTPUT_BYTES};

use super::failure::{Outcome, invalid};
use super::paths::{Home, readable};
use super::walk::{describe_unread, walk};

pub fn list(home: &Home, wanted: &ListArguments) -> Outcome<String> {
    let root = home.resolve(wanted.path.as_deref().unwrap_or("."));
    let walked = walk(&root, wanted.glob.as_deref(), wanted.hidden)?;
    if wanted.depth == Some(0) {
        return Err(invalid("depth must be at least 1; leave it out to list every level"));
    }

    let depth = wanted.depth.unwrap_or(usize::MAX);
    let entries: BTreeSet<_> = walked.files.iter().filter_map(|file| entry(&root, file, depth)).collect();
    let mut text = String::new();
    for (kept, entry) in entries.iter().enumerate() {
        if kept == MOST_LINES || text.len() + entry.len() + 1 > MOST_OUTPUT_BYTES {
            let left = entries.len() - kept;
            text += &format!("[{left} more entries; narrow the listing with path, depth or glob]\n");
            break;
        }

        text += entry;
        text.push('\n');
    }

    if walked.unread.is_empty() {
        if entries.is_empty() {
            text += "No files.\n";
        }
        return Ok(text);
    }

    if entries.is_empty() {
        text += "No files in the directories read.\n";
    }
    let unread: Vec<_> = walked
        .unread
        .iter()
        .map(|unread| (below(&root, &unread.path).to_path_buf(), unread.error.to_string()))
        .collect();
    text += &describe_unread(&unread, ["what is in it is not listed", "what is in them is not listed"]);
    text.push('\n');
    Ok(text)
}

fn entry(root: &Path, file: &Path, depth: usize) -> Option<String> {
    let inside = file.strip_prefix(root).ok()?;
    let parts: Vec<_> = inside.iter().collect();
    if depth < parts.len() {
        let folder: PathBuf = parts[..depth].iter().collect();
        return Some(format!("{}/", readable(&folder).display()));
    }

    Some(readable(below(root, file)).to_string_lossy().into_owned())
}

fn below<'p>(root: &Path, path: &'p Path) -> &'p Path {
    path.strip_prefix(root).ok().filter(|below| !below.as_os_str().is_empty()).unwrap_or(path)
}
