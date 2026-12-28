use std::error::Error;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use ignore::overrides::OverrideBuilder;

use super::excerpt::excerpt;
use super::failure::{Outcome, failed, invalid};
use super::paths::readable;

const MOST_UNREAD: usize = 20;
const MOST_UNREAD_BYTES: usize = 4 * 1024;
const LONGEST_REASON: usize = 200;
const LONGEST_PATH: usize = 500;

#[derive(Default)]
pub struct Walked {
    pub files: Vec<PathBuf>,
    pub unread: Vec<Unread>,
}

pub struct Unread {
    pub path: PathBuf,
    pub error: io::Error,
}

pub fn walk(root: &Path, glob: Option<&str>, hidden: bool) -> Outcome<Walked> {
    let shown = root.to_string_lossy();
    let hidden = hidden || glob.is_some_and(names_hidden);
    let mut builder = WalkBuilder::new(root);
    builder.hidden(false).filter_entry(move |entry| {
        let name = entry.file_name();
        let is_folder = entry.file_type().is_some_and(|kind| kind.is_dir());
        let is_dotted = name.as_encoded_bytes().starts_with(b".");

        entry.depth() == 0
            || if hidden { name != ".git" } else { !is_dotted && !(is_folder && name == "target") }
    });

    if let Some(glob) = glob {
        let only = OverrideBuilder::new(root).add(glob).and_then(|only| only.build());
        builder.overrides(only.map_err(|error| invalid(format!("bad glob: {error}")))?);
    }

    let mut walked = Walked::default();
    for entry in builder.build() {
        match entry {
            Ok(entry) if entry.file_type().is_some_and(|kind| kind.is_file()) => {
                walked.files.push(entry.into_path());
            }
            Ok(_) => {}
            Err(error) => walked.unread.extend(unread(error)),
        }
    }

    if walked.files.is_empty() && walked.unread.is_empty() {
        let exists = root.try_exists().map_err(|error| failed(&shown, &error))?;
        if !exists {
            return Err(failed(&shown, &io::Error::new(ErrorKind::NotFound, "no such file or directory")));
        }
    }

    Ok(walked)
}

pub fn describe_unread(unread: &[(PathBuf, String)], [of_one, of_many]: [&str; 2]) -> String {
    let count = unread.len();
    let (noun, effect) = if count == 1 { ("path", of_one) } else { ("paths", of_many) };
    let mut named = Vec::new();
    let mut bytes = 0;

    for (path, reason) in unread.iter().take(MOST_UNREAD) {
        let path = excerpt(&readable(path).to_string_lossy(), None, LONGEST_PATH).marked();
        let one = format!("{path} ({})", excerpt(reason, None, LONGEST_REASON).marked());
        if !named.is_empty() && bytes + one.len() > MOST_UNREAD_BYTES {
            break;
        }

        bytes += one.len();
        named.push(one);
    }

    if count > named.len() {
        named.push(format!("and {} more", count - named.len()));
    }
    format!("[could not read {count} {noun}, so {effect}: {}]", named.join(", "))
}

fn names_hidden(glob: &str) -> bool {
    glob.split(['/', '\\']).any(|part| part.starts_with('.') && part != "." && part != "..")
}

fn unread(error: ignore::Error) -> Option<Unread> {
    let path = path_of(&error)?.to_path_buf();
    let error = plain(error.into_io_error()?);

    (error.kind() != ErrorKind::NotFound).then_some(Unread { path, error })
}

fn path_of(error: &ignore::Error) -> Option<&Path> {
    match error {
        ignore::Error::WithPath { path, .. } => Some(path),
        ignore::Error::WithDepth { err, .. } | ignore::Error::WithLineNumber { err, .. } => path_of(err),
        _ => None,
    }
}

fn plain(error: io::Error) -> io::Error {
    let cause = error.get_ref().and_then(Error::source);
    let code = cause.and_then(|cause| cause.downcast_ref::<io::Error>()).and_then(io::Error::raw_os_error);
    code.map_or(error, io::Error::from_raw_os_error)
}
