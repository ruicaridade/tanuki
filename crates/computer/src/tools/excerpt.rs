use std::ops::Range;

pub const CUT_MARK: &str = " […]";
pub const LONGEST_LINE: usize = 2_000;
pub const CHUNK_BYTES: usize = 10_000;

pub struct Excerpt<'l> {
    pub kept: &'l str,
    bytes: usize,
    span: Option<Range<usize>>,
    before: usize,
}

#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub path: &'a str,
    pub line: usize,
}

pub fn excerpt(line: &str, span: Option<Range<usize>>, characters: usize) -> Excerpt<'_> {
    let end = line.char_indices().nth(characters).map_or(line.len(), |(end, _)| end);
    Excerpt { kept: &line[..end], bytes: line.len(), span, before: 0 }
}

impl Excerpt<'_> {
    pub fn after(self, before: usize) -> Self {
        Self { before, ..self }
    }

    pub fn is_cut(&self) -> bool {
        self.kept.len() < self.bytes
    }

    pub fn marked(&self) -> String {
        format!("{}{}", self.kept, if self.is_cut() { CUT_MARK } else { "" })
    }

    pub fn hidden(&self) -> Option<&Range<usize>> {
        let kept = self.kept.len();
        self.span
            .as_ref()
            .filter(|span| self.is_cut() && (span.end > kept || (span.is_empty() && span.start >= kept)))
    }

    pub fn mark(&self, what: &str, source: Option<Source<'_>>) -> String {
        if !self.is_cut() {
            return String::new();
        }
        let Some(span) = self.hidden() else {
            return CUT_MARK.to_owned();
        };

        let kept = self.kept.len() + self.before;
        let bytes = self.bytes + self.before;
        let start = span.start + self.before;
        let place = if span.is_empty() {
            format!("after byte {start}")
        } else {
            format!("at bytes {}-{}", start + 1, span.end + self.before)
        };
        let how = source.map_or_else(String::new, |source| {
            let first = (self.kept.len() + 1).max((span.start + 1).saturating_sub(CHUNK_BYTES / 2));
            let from = first + self.before;
            let to = (from + CHUNK_BYTES - 1).min(bytes);
            format!(": in `shell`, {} shows bytes {from}-{to}", line_bytes(source, from, to))
        });

        format!(" [… cut at byte {kept} of {bytes}; {what} is {place}{how}]")
    }
}

pub fn line_bytes(source: Source<'_>, from: usize, to: usize) -> String {
    let Source { path, line } = source;
    format!("`sed -n '{line}p;{line}q' {path} | cut -b {from}-{to} | LC_ALL=C fold -b -w {LONGEST_LINE}`")
}

pub fn shell_path(path: &str) -> Option<String> {
    path.starts_with('/').then(|| format!("'{}'", path.replace('\'', "'\\''")))
}
