use std::collections::BTreeMap;
use std::ops::Range;
use std::time::Duration;

use similar::{Change, ChangeTag, TextDiff};

use super::excerpt::{Source, excerpt};

const MOST_LISTED: usize = 8;
const MOST_SHOWN: usize = 60;
const MOST_SHOWN_TOGETHER: usize = 30;
const LONGEST_LINE: usize = 300;
const CONTEXT: usize = 3;
const MARK: char = '\u{feff}';

#[derive(Clone, Copy)]
enum Place {
    Lines(usize, usize),
    Removed(usize),
}

pub struct Changes {
    places: Vec<Place>,
    spans: BTreeMap<usize, Range<usize>>,
    grown: i64,
}

impl Changes {
    pub fn between(before: &str, after: &str) -> Self {
        let mut configuration = TextDiff::configure();
        let diff = configuration.timeout(Duration::from_millis(100)).diff_lines(before, after);
        let every: Vec<_> = diff.iter_all_changes().collect();
        let mut changes = Self { places: Vec::new(), spans: BTreeMap::new(), grown: 0 };
        let mut runs = every.chunk_by(|one, other| is_kept(one) == is_kept(other)).peekable();
        let mut at = 1;

        while let Some(run) = runs.next() {
            if run.first().is_some_and(is_kept) {
                at += run.len();
                continue;
            }

            let lines = |tag| run.iter().filter(move |change| change.tag() == tag).map(line);
            let removed: Vec<_> = lines(ChangeTag::Delete).collect();
            let added = lines(ChangeTag::Insert).count();
            changes.places.push(match added {
                0 if runs.peek().is_none() => Place::Removed(at.saturating_sub(1).max(1)),
                0 => Place::Removed(at),
                added => Place::Lines(at, at + added - 1),
            });
            for (index, new) in lines(ChangeTag::Insert).enumerate() {
                let span = removed.get(index).map_or(0..new.len(), |old| difference(old, new));
                changes.spans.insert(at + index, span);
            }

            changes.grown += added as i64 - removed.len() as i64;
            at += added;
        }

        changes
    }

    pub fn summary(&self) -> String {
        let label = match self.places.as_slice() {
            [Place::Removed(_)] => "line ",
            [Place::Lines(first, last)] if first == last => "line ",
            [Place::Removed(_), ..] => "",
            _ => "lines ",
        };
        let listed = self.places.iter().take(MOST_LISTED).map(|place| match *place {
            Place::Lines(first, last) if first == last => first.to_string(),
            Place::Lines(first, last) => format!("{first}-{last}"),
            Place::Removed(at) if self.places.len() == 1 => at.to_string(),
            Place::Removed(at) => format!("line {at}"),
        });
        let mut summary = format!("{label}{}", listed.collect::<Vec<_>>().join(", "));

        let more = self.places.len().saturating_sub(MOST_LISTED);
        if more > 0 {
            summary += &format!(", and {more} more");
        }
        if self.grown != 0 {
            let noun = if self.grown.abs() == 1 { "line" } else { "lines" };
            summary += &format!(" ({:+} {noun})", self.grown);
        }
        summary
    }

    pub fn show(&self, text: &str, path: Option<&str>) -> String {
        let is_marked = text.starts_with(MARK);
        let lines: Vec<_> = text.strip_prefix(MARK).unwrap_or(text).lines().collect();
        let runs = self.surroundings(lines.len());
        let mut out = String::new();
        let mut shown = 0;

        for (index, &(first, last)) in runs.iter().enumerate() {
            if shown >= MOST_SHOWN {
                let left = runs.len() - index;
                out += &format!("\n[{left} more changed places not shown; read them to see them]");
                break;
            }

            out += &format!("\n[lines {first}-{last}]");
            let count = last - first + 1;
            let half = MOST_SHOWN_TOGETHER / 2;
            let hidden = if count > MOST_SHOWN_TOGETHER { first + half..last - half + 1 } else { 0..0 };
            for (number, line) in (first..=last).zip(&lines[first - 1..]) {
                if number == hidden.start {
                    out += &format!("\n[… {} lines]", hidden.len());
                }
                if hidden.contains(&number) {
                    continue;
                }

                let before = if number == 1 && is_marked { MARK.len_utf8() } else { 0 };
                let cut = excerpt(line, self.spans.get(&number).cloned(), LONGEST_LINE).after(before);
                let source = path.map(|path| Source { path, line: number });
                out += &format!("\n{}{}", cut.kept, cut.mark("the change", source));
                shown += 1;
            }
        }

        out
    }

    fn surroundings(&self, lines: usize) -> Vec<(usize, usize)> {
        let mut runs: Vec<(usize, usize)> = Vec::new();

        for place in &self.places {
            let (first, last) = match *place {
                Place::Lines(first, last) => (first, last),
                Place::Removed(at) => (at, at.saturating_sub(1)),
            };
            let first = first.saturating_sub(CONTEXT).max(1);
            let last = (last + CONTEXT).min(lines);

            match runs.last_mut() {
                Some((_, end)) if first <= *end + 1 => *end = (*end).max(last),
                _ if first <= last => runs.push((first, last)),
                _ => {}
            }
        }

        runs
    }
}

fn is_kept(change: &Change<&str>) -> bool {
    change.tag() == ChangeTag::Equal
}

fn line<'t>(change: &Change<&'t str>) -> &'t str {
    change.value().trim_end_matches(['\n', '\r'])
}

fn difference(old: &str, new: &str) -> Range<usize> {
    let same = |pairs: &mut dyn Iterator<Item = (char, char)>| -> usize {
        pairs.take_while(|(one, other)| one == other).map(|(one, _)| one.len_utf8()).sum()
    };
    let start = same(&mut old.chars().zip(new.chars()));
    let end = same(&mut old[start..].chars().rev().zip(new[start..].chars().rev()));

    start..new.len() - end
}
