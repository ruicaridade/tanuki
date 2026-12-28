use std::borrow::Cow;
use std::ops::Range;

use tanuki_protocol::{EditArguments, MOST_TEXT_BYTES, Replacement};

use super::changes::Changes;
use super::excerpt::shell_path;
use super::failure::{Outcome, failed, invalid, unreadable};
use super::matching::{Miss, explain_ambiguous, locate, nearest};
use super::paths::Home;
use super::read::Endings;
use super::seen::{Fingerprint, Seen};
use super::storage;

const MARK: char = '\u{feff}';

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
    let raw = storage::read(&resolved, MOST_TEXT_BYTES)
        .and_then(storage::Contents::text)
        .map_err(|error| unreadable(&path, &error))?;
    let is_changed = seen.last(&resolved).is_some_and(|last| last != Fingerprint::of(raw.as_bytes()));

    let edited = apply(&path, &raw, &wanted.edits, is_changed)?;
    storage::replace(&resolved, edited.text.as_bytes()).map_err(|error| {
        seen.forget(&resolved);
        failed(&path, &error)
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
