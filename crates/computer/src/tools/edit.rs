use std::borrow::Cow;
use std::io::{self, ErrorKind};
use std::ops::Range;

use tanuki_protocol::{EditArguments, MOST_TEXT_BYTES, Replacement};

use super::changes::Changes;
use super::excerpt::shell_path;
use super::failure::{Outcome, failed, invalid, unreadable};
use super::matching::{Miss, explain_ambiguous, locate, nearest};
use super::paths::Home;
use super::read::Endings;
use super::seen::{Fingerprint, Seen};
use super::storage::{self, Contents};

const MARK: char = '\u{feff}';
const ATTEMPTS: usize = 10;
const UNSETTLED: &str = "the file kept changing while it was edited, so nothing was written; wait until \
                         whatever writes to it is done, then send the edits again";

struct Edited {
    text: String,
    changes: Changes,
    replaced: usize,
    notes: Vec<String>,
}

struct Refusal {
    reason: String,
    closest: Option<String>,
}

struct Decoded<'a> {
    text: Cow<'a, str>,
    is_marked: bool,
    is_crlf: bool,
}

pub fn edit(home: &Home, seen: &Seen, wanted: &EditArguments) -> Outcome<String> {
    let resolved = home.resolve(&wanted.path);
    let path = resolved.to_string_lossy();
    let contents = storage::read(&resolved, MOST_TEXT_BYTES).map_err(|error| unreadable(&path, &error))?;

    let edited = settle(&path, contents, &wanted.edits, seen.last(&resolved), |bytes, held| {
        storage::replace_seen(&resolved, bytes, held).map_err(|error| {
            seen.forget(&resolved);
            failed(&path, &error)
        })
    })?;
    seen.saw(&resolved, edited.text.as_bytes());

    let mut reply = format!("Edited {}: ", wanted.path);
    if edited.replaced != wanted.edits.len() {
        reply += &format!("{} replacements, ", edited.replaced);
    }
    reply += &format!("{}.", edited.changes.summary());
    for note in edited.notes {
        reply += &format!("\nNote: {note}");
    }
    reply += &edited.changes.show(&edited.text, shell_path(&path).as_deref());
    Ok(reply)
}

fn settle(
    path: &str,
    mut contents: Contents,
    edits: &[Replacement],
    last: Option<Fingerprint>,
    mut replace: impl FnMut(&[u8], Fingerprint) -> Outcome<Option<Contents>>,
) -> Outcome<Edited> {
    for _ in 0..ATTEMPTS {
        let raw = contents.text().map_err(|error| unreadable(path, &error))?;
        let held = Fingerprint::of(raw.as_bytes());
        let edited = apply(path, &raw, edits, last.is_some_and(|last| last != held))?;

        match replace(edited.text.as_bytes(), held)? {
            None => return Ok(edited),
            Some(newer) => contents = newer,
        }
    }

    Err(failed(path, &io::Error::new(ErrorKind::ResourceBusy, UNSETTLED)))
}

fn apply(path: &str, raw: &str, edits: &[Replacement], is_changed: bool) -> Outcome<Edited> {
    if edits.is_empty() {
        return Err(invalid(format!(
            "`edits` is empty, so `{path}` was not changed; give at least one {{\"old_text\", \"new_text\"}}"
        )));
    }

    let file = Decoded::new(raw);
    let mut text = file.text.to_string();
    let mut applied: Vec<&Replacement> = Vec::new();
    let mut places: Vec<usize> = Vec::new();
    let mut replaced = 0;
    let mut notes = Vec::new();
    let mut refusals = Vec::new();

    for (index, replacement) in edits.iter().enumerate() {
        let label = if edits.len() > 1 { format!("edits[{index}]: ") } else { String::new() };
        let (old, new) = (lf(&replacement.old_text), lf(&replacement.new_text));
        let refuse = |reason: &str| Refusal { reason: format!("{label}{reason}"), closest: None };

        if old.is_empty() {
            refusals.push(refuse(
                "`old_text` is empty; to add text, replace a nearby line with itself plus the new text",
            ));
            continue;
        }
        if old == new {
            refusals.push(refuse(
                "`old_text` and `new_text` are the same, so it changes nothing; drop it or fix `new_text`",
            ));
            continue;
        }

        match locate(&text, &old, replacement.replace_all) {
            Ok(found) => {
                notes.extend(found.note.map(|note| format!("{label}{note}")));
                replaced += found.spans.len();
                text = splice(&text, &found.spans, &new);
                applied.push(replacement);
                places.push(index);
            }
            Err(Miss::Ambiguous { lines, is_exact }) => {
                refusals.push(refuse(&explain_ambiguous(&lines, is_exact)));
            }
            Err(Miss::NotFound) => {
                if let Some(earlier) = changed_by(&file.text, &applied, &old, replacement.replace_all) {
                    let earlier = places[earlier];
                    refusals.push(refuse(&format!(
                        "`old_text` was in the file, but edits[{earlier}], applied before it, changed that \
                         text; match the text as edits[{earlier}] leaves it, or make this change in \
                         edits[{earlier}]"
                    )));
                    continue;
                }

                let near = if is_changed { None } else { nearest(&text, &old) };
                let whose = if edits.len() > 1 { format!("of edits[{index}] ") } else { String::new() };
                refusals.push(Refusal {
                    reason: format!("{label}{}", not_found(path, is_changed, near.is_some())),
                    closest: near.map(|near| {
                        format!("The closest text to the `old_text` {whose}is {}:\n{}", near.lines, near.text)
                    }),
                });
            }
        }
    }

    if !refusals.is_empty() {
        return Err(invalid(explain(path, edits.len(), &refusals)));
    }
    if text == file.text {
        return Err(invalid(format!(
            "the edits leave the file as it was; check `new_text`. `{path}` was not changed; fix the call and \
             send all of its edits again."
        )));
    }

    let changes = Changes::between(&file.text, &text);
    Ok(Edited { text: file.encode(&text), changes, replaced, notes })
}

fn changed_by(original: &str, applied: &[&Replacement], old: &str, replace_all: bool) -> Option<usize> {
    let mut text = original.to_owned();

    for (place, earlier) in applied.iter().enumerate() {
        locate(&text, old, replace_all).ok()?;
        let found = locate(&text, &lf(&earlier.old_text), earlier.replace_all).ok()?;
        text = splice(&text, &found.spans, &lf(&earlier.new_text));

        if locate(&text, old, replace_all).is_err() {
            return Some(place);
        }
    }

    None
}

fn splice(text: &str, spans: &[Range<usize>], new: &str) -> String {
    let mut spliced = String::with_capacity(text.len());
    let mut at = 0;

    for span in spans {
        spliced += &text[at..span.start];
        spliced += new;
        at = span.end;
    }

    spliced + &text[at..]
}

fn not_found(path: &str, is_changed: bool, is_near: bool) -> String {
    let next = if is_changed {
        format!(
            ": `{path}` changed since it was last read, so read it again and copy `old_text` from what it holds \
             now"
        )
    } else if is_near {
        "; copy it from the closest text in the file, shown below".to_owned()
    } else {
        ", and nothing in the file is close to it; check the path and the text".to_owned()
    };

    format!("`old_text` was not found, not even ignoring trailing whitespace{next}")
}

fn explain(path: &str, count: usize, refusals: &[Refusal]) -> String {
    let reasons: Vec<_> = refusals.iter().map(|refusal| refusal.reason.as_str()).collect();
    let reasons = reasons.join(".\n");
    let mut explained = match refusals.len() {
        1 if count == 1 => {
            format!("{reasons}. `{path}` was not changed; fix the edit and send it again.")
        }
        1 => format!(
            "{reasons}. No edit was applied, so `{path}` was not changed. Send all {count} edits again, with \
             this one fixed."
        ),
        failed => format!(
            "{failed} of the {count} edits failed:\n{reasons}.\nNo edit was applied, so `{path}` was not \
             changed. Send all {count} edits again, with these fixed."
        ),
    };

    for closest in refusals.iter().filter_map(|refusal| refusal.closest.as_deref()) {
        explained += &format!("\n{closest}");
    }
    explained
}

fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

impl<'a> Decoded<'a> {
    fn new(raw: &'a str) -> Self {
        let body = raw.strip_prefix(MARK);
        let is_marked = body.is_some();
        let body = body.unwrap_or(raw);
        let is_crlf = Endings::of(body) == Endings::Crlf;
        let text = if is_crlf { Cow::Owned(lf(body)) } else { Cow::Borrowed(body) };

        Self { text, is_marked, is_crlf }
    }

    fn encode(&self, text: &str) -> String {
        let body = if self.is_crlf { text.replace('\n', "\r\n") } else { text.to_owned() };
        if self.is_marked { format!("{MARK}{body}") } else { body }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn edit_while(change: impl Fn(usize, &str) -> Option<String>) -> (Outcome<Edited>, usize, String) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("log.txt");
        fs::write(&path, "one\n").unwrap();
        let contents = storage::read(&path, MOST_TEXT_BYTES).unwrap();
        let edits =
            [Replacement { old_text: "one".to_owned(), new_text: "first".to_owned(), replace_all: false }];

        let mut attempts = 0;
        let edited = settle("log.txt", contents, &edits, None, |bytes, held| {
            attempts += 1;
            if let Some(changed) = change(attempts, &fs::read_to_string(&path).unwrap()) {
                fs::write(&path, changed).unwrap();
            }
            storage::replace_seen(&path, bytes, held).map_err(|error| failed("log.txt", &error))
        });
        (edited, attempts, fs::read_to_string(&path).unwrap())
    }

    #[test]
    fn an_edit_keeps_what_another_process_wrote_meanwhile() {
        let (edited, attempts, held) =
            edit_while(|attempt, now| (attempt <= 2).then(|| format!("{now}line {attempt}\n")));

        assert_eq!(held, "first\nline 1\nline 2\n");
        assert_eq!(edited.ok().unwrap().text, held);
        assert_eq!(attempts, 3);
    }

    #[test]
    fn an_edit_whose_text_disappears_meanwhile_changes_nothing() {
        let (edited, _, held) = edit_while(|_, _| Some("two\n".to_owned()));

        assert!(edited.err().unwrap().message.contains("`old_text` was not found"));
        assert_eq!(held, "two\n");
    }

    #[test]
    fn a_file_that_never_settles_is_left_alone() {
        let (edited, attempts, held) = edit_while(|_, now| Some(format!("{now}more\n")));

        assert!(edited.err().unwrap().message.contains("kept changing"));
        assert_eq!(attempts, ATTEMPTS);
        assert_eq!(held, format!("one\n{}", "more\n".repeat(ATTEMPTS)));
    }
}
