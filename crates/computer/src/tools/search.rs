use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::{fs, io};

use regex::Regex;
use tanuki_protocol::{MOST_MATCHED_FILES, MOST_MATCHES, MOST_TEXT_BYTES, SearchArguments};

use super::excerpt::{Source, excerpt, shell_path};
use super::failure::{Outcome, invalid};
use super::paths::{Home, readable, real_path};
use super::storage;
use super::walk::{describe_unread, walk};

const LONGEST_MATCH: usize = 300;

#[derive(Default)]
struct Found {
    lines: Vec<String>,
    stopped: bool,
    skipped: usize,
    unread: Vec<(PathBuf, String)>,
}

enum Content {
    Text(String),
    Missing,
    Unsearchable,
}

pub fn search(home: &Home, wanted: &SearchArguments) -> Outcome<String> {
    let given = wanted.path.as_deref().unwrap_or(".");
    let base = (Path::new(given).is_relative() && !Path::new(given).starts_with("~")).then_some(&home.0);
    let shown = |path: &Path| match base.and_then(|base| path.strip_prefix(base).ok()) {
        Some(below) if !below.as_os_str().is_empty() => readable(below),
        _ => path.to_path_buf(),
    };

    let pattern = Regex::new(&wanted.pattern).map_err(|error| invalid(format!("bad pattern: {error}")))?;
    let walked = walk(&home.join(given), wanted.glob.as_deref(), wanted.hidden)?;
    let unread = walked.unread.iter().map(|unread| (shown(&unread.path), unread.error.to_string()));
    let mut found = Found { unread: unread.collect(), ..Found::default() };
    let lists_all = wanted.files && wanted.pattern.is_empty();
    let most = if wanted.files { MOST_MATCHED_FILES } else { MOST_MATCHES };

    for file in &walked.files {
        if lists_all {
            found.lines.push(shown(file).display().to_string());
        } else {
            let text = match content(file) {
                Ok(Content::Text(text)) => text,
                Ok(Content::Missing) => continue,
                Ok(Content::Unsearchable) => {
                    found.skipped += 1;
                    continue;
                }
                Err(error) => {
                    found.unread.push((shown(file), error.to_string()));
                    continue;
                }
            };

            if !wanted.files {
                let left = most - found.lines.len();
                found.lines.extend(matches(&pattern, &text, file, &shown(file)).take(left));
            } else if text.lines().any(|line| pattern.is_match(line)) {
                found.lines.push(shown(file).display().to_string());
            }
        }

        if found.lines.len() == most {
            found.stopped = true;
            break;
        }
    }

    Ok(render(found, wanted.files))
}

fn matches<'t>(
    pattern: &'t Regex,
    text: &'t str,
    file: &'t Path,
    shown: &Path,
) -> impl Iterator<Item = String> + use<'t> {
    let shown = shown.display().to_string();
    let mut is_explained = false;

    text.lines().enumerate().filter_map(move |(number, line)| {
        let number = number + 1;
        let cut = excerpt(line, Some(pattern.find(line)?.range()), LONGEST_MATCH);
        let path = (cut.hidden().is_some() && !is_explained)
            .then(|| shell_path(&real_path(file).to_string_lossy()))
            .flatten();
        is_explained |= path.is_some();
        let source = path.as_deref().map(|path| Source { path, line: number });

        Some(format!("{shown}:{number}: {}{}", cut.kept, cut.mark("the match", source)))
    })
}

fn content(file: &Path) -> io::Result<Content> {
    let read = fs::metadata(file).and_then(|known| {
        if !known.is_file() || known.len() > MOST_TEXT_BYTES {
            return Ok(None);
        }
        storage::read(file, MOST_TEXT_BYTES).map(Some)
    });

    match read {
        Ok(Some(contents)) => Ok(contents.text().map_or(Content::Unsearchable, Content::Text)),
        Ok(None) => Ok(Content::Unsearchable),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Content::Missing),
        Err(error) => Err(error),
    }
}

fn render(found: Found, files: bool) -> String {
    let Found { mut lines, stopped, skipped, unread } = found;
    if lines.is_empty() && unread.is_empty() && skipped == 0 {
        return "No matches.".to_owned();
    }

    if lines.is_empty() {
        lines.push("No matches in the files read.".to_owned());
    }
    if stopped && files {
        lines.push(format!("[stopped at {MOST_MATCHED_FILES} files; narrow the search with path or glob]"));
    } else if stopped {
        lines.push(format!("[stopped at {MOST_MATCHES} matches]"));
    }
    if skipped > 0 {
        let files = if skipped == 1 { "1 file".to_owned() } else { format!("{skipped} files") };
        lines.push(format!(
            "[skipped {files}: larger than {} MB, not a regular file, or not text; `shell` with `grep -a` \
             searches them]",
            MOST_TEXT_BYTES / 1024 / 1024
        ));
    }
    if !unread.is_empty() {
        lines.push(describe_unread(&unread, ["it was not searched", "they were not searched"]));
    }

    lines.join("\n")
}
