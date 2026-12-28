use std::io::{self, ErrorKind};
use std::path::Path;

use tanuki_protocol::{FileToolError, MOST_TEXT_BYTES, WriteArguments};

use super::failure::{Outcome, failed, invalid};
use super::paths::{Home, is_image};
use super::seen::{Fingerprint, Seen};
use super::storage::{self, Contents};

pub fn write(home: &Home, seen: &Seen, wanted: &WriteArguments) -> Outcome<String> {
    let WriteArguments { path: asked, content } = wanted;
    let path = home.resolve(asked);
    let fail = |error: io::Error| {
        seen.forget(&path);
        failed(&path.to_string_lossy(), &error)
    };

    let replaced = match seen.last(&path) {
        Some(held) => match replace(&path, content.as_bytes(), held) {
            Ok(replaced) => Some(replaced),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(fail(error)),
        },
        None => None,
    };

    let done = match replaced {
        Some(Ok(lines)) => {
            let lines = if lines == 1 { "1 line".to_owned() } else { format!("{lines} lines") };
            format!("Replaced {asked}, which had {lines}.")
        }
        Some(Err(now)) => return Err(refused(asked, &path, now, "changed since you last read or wrote it")),
        None => match storage::create(&path, content.as_bytes()).map_err(fail)? {
            None => format!("Created {asked}."),
            Some(now) => return Err(refused(asked, &path, now, "has not been read by you yet")),
        },
    };

    seen.saw(&path, content.as_bytes());
    Ok(done)
}

fn replace(path: &Path, content: &[u8], held: Fingerprint) -> io::Result<Result<usize, Contents>> {
    let before = storage::read(path, MOST_TEXT_BYTES)?;

    Ok(match storage::replace_seen(path, content, held)? {
        Some(now) => Err(now),
        None => Ok(count_lines(&before.bytes)),
    })
}

fn count_lines(bytes: &[u8]) -> usize {
    let breaks = bytes.iter().filter(|byte| **byte == b'\n').count();
    let is_unended = bytes.last().is_some_and(|last| *last != b'\n');
    breaks + usize::from(is_unended)
}

fn refused(asked: &str, path: &Path, now: Contents, reason: &str) -> FileToolError {
    let kind = if is_image(path) {
        "an image".to_owned()
    } else if now.size > MOST_TEXT_BYTES {
        format!("larger than {} MB", MOST_TEXT_BYTES / (1024 * 1024))
    } else if now.text().is_err() {
        "not UTF-8 text".to_owned()
    } else {
        return invalid(format!(
            "`{asked}` {reason}, so nothing was written: read it, then write it again from what it holds now, \
             or change part of it with `edit`"
        ));
    };

    invalid(format!(
        "`{asked}` exists and is {kind}, which `read` does not show as text, so nothing was written: to \
         replace it, remove it with `rm` in `shell`, then write it again"
    ))
}
