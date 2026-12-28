use std::ops::Range;

use super::excerpt::excerpt;

const MOST_LISTED: usize = 8;
const MOST_CLOSEST: usize = 20;
const LONGEST_LINE: usize = 300;
const NOT_EXACT: &str = "`old_text` matched only after evening out trailing whitespace and quote, dash or space \
                         characters; copy text exactly next time";

pub struct Found {
    pub spans: Vec<Range<usize>>,
    pub note: Option<&'static str>,
}

pub enum Miss {
    NotFound,
    Ambiguous { lines: Vec<usize>, is_exact: bool },
}

pub struct Near {
    pub lines: String,
    pub text: String,
}

struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

pub fn locate(text: &str, old: &str, replace_all: bool) -> Result<Found, Miss> {
    let exact: Vec<_> = text.match_indices(old).map(|(start, _)| start..start + old.len()).collect();
    if exact.len() == 1 || (replace_all && !exact.is_empty()) {
        return Ok(Found { spans: exact, note: None });
    }
    if !exact.is_empty() {
        let line_of = |span: &Range<usize>| text[..span.start].matches('\n').count() + 1;
        return Err(Miss::Ambiguous { lines: exact.iter().map(line_of).collect(), is_exact: true });
    }
    if replace_all {
        return Err(Miss::NotFound);
    }

    let lines = Lines::new(text);
    let wanted = loose_lines(old);
    match lines.alike(&wanted).as_slice() {
        [] => Err(Miss::NotFound),
        [start] => {
            let span = lines.span(*start, wanted.len(), old.ends_with('\n'));
            Ok(Found { spans: vec![span], note: Some(NOT_EXACT) })
        }
        starts => {
            Err(Miss::Ambiguous { lines: starts.iter().map(|start| start + 1).collect(), is_exact: false })
        }
    }
}

pub fn explain_ambiguous(lines: &[usize], is_exact: bool) -> String {
    let listed: Vec<_> = lines.iter().take(MOST_LISTED).map(ToString::to_string).collect();
    let more = match lines.len().saturating_sub(MOST_LISTED) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    let how = if is_exact { "" } else { "does not match exactly, and loosely " };
    let every = if is_exact { ", or set `replace_all` to change every one" } else { "" };

    format!(
        "`old_text` {how}matches {} places, starting at lines {}{more}; add the lines around the one to change \
         so it matches once{every}",
        lines.len(),
        listed.join(", ")
    )
}

pub fn nearest(text: &str, old: &str) -> Option<Near> {
    let lines = Lines::new(text);
    let count = lines.starts.len();
    let wanted = loose_lines(old);
    let size = wanted.len().min(count).max(1);
    let keys: Vec<_> = (0..count).map(|index| loose(lines.line(index))).collect();
    let compared = size.min(MOST_CLOSEST);
    let mut best: Option<(f64, usize)> = None;

    for start in 0..=count.saturating_sub(size) {
        let pairs = wanted.iter().zip(keys.iter().skip(start)).take(compared);
        let score = pairs.map(|(wanted, have)| likeness(wanted, have)).sum::<f64>() / compared as f64;
        if best.is_none_or(|(most, _)| score > most) {
            best = Some((score, start));
        }
    }

    let (_, start) = best.filter(|(score, _)| *score >= 0.5)?;
    let shown = (start..start + size).take(MOST_CLOSEST);
    let shown: Vec<_> = shown.map(|index| excerpt(lines.line(index), None, LONGEST_LINE).marked()).collect();
    let mut text = shown.join("\n");
    if size > MOST_CLOSEST {
        text += &format!("\n[… {} more lines]", size - MOST_CLOSEST);
    }
    let lines = match size {
        1 => format!("line {}", start + 1),
        _ => format!("lines {}-{}", start + 1, start + size),
    };

    Some(Near { lines, text })
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let mut next = 0;
        let starts = text.split_inclusive('\n').map(|line| {
            let start = next;
            next += line.len();
            start
        });

        Self { text, starts: starts.collect() }
    }

    fn end(&self, index: usize) -> usize {
        self.starts.get(index + 1).copied().unwrap_or(self.text.len())
    }

    fn line(&self, index: usize) -> &'a str {
        let Some(start) = self.starts.get(index) else {
            return "";
        };
        let line = &self.text[*start..self.end(index)];
        line.strip_suffix('\n').unwrap_or(line)
    }

    fn alike(&self, wanted: &[String]) -> Vec<usize> {
        if wanted.iter().all(String::is_empty) {
            return Vec::new();
        }

        let keys: Vec<_> = (0..self.starts.len()).map(|index| loose(self.line(index))).collect();
        let windows = keys.windows(wanted.len()).enumerate();
        windows.filter(|(_, window)| *window == wanted).map(|(start, _)| start).collect()
    }

    fn span(&self, start: usize, count: usize, with_break: bool) -> Range<usize> {
        let first = self.starts[start];
        let last = start + count - 1;
        let end = if with_break { self.end(last) } else { self.starts[last] + self.line(last).len() };
        first..end
    }
}

fn loose_lines(text: &str) -> Vec<String> {
    text.strip_suffix('\n').unwrap_or(text).split('\n').map(loose).collect()
}

fn loose(line: &str) -> String {
    let plain = |character| match character {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => '\'',
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' => '"',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        '\u{00A0}' | '\u{2002}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => ' ',
        other => other,
    };

    line.trim_end().chars().map(plain).collect()
}

fn likeness(one: &str, other: &str) -> f64 {
    let (one, other): (Vec<_>, Vec<_>) = (one.chars().collect(), other.chars().collect());
    let longest = one.len().max(other.len());
    if longest == 0 {
        return 1.0;
    }

    let start = one.iter().zip(&other).take_while(|(one, other)| one == other).count();
    let left = one.len().min(other.len()) - start;
    let ends = one.iter().rev().zip(other.iter().rev()).take(left);
    let end = ends.take_while(|(one, other)| one == other).count();
    (start + end) as f64 / longest as f64
}
