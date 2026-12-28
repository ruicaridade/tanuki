use std::path::Path;

use base64::prelude::{BASE64_STANDARD, Engine};
use tanuki_protocol::{
    Image, ImageType, MOST_IMAGE_BYTES, MOST_LINES, MOST_OUTPUT_BYTES, MOST_TEXT_BYTES, ReadArguments,
    ToolContent,
};

use super::excerpt::{CHUNK_BYTES, CUT_MARK, LONGEST_LINE, Source, excerpt, line_bytes, shell_path};
use super::failure::{Outcome, invalid, unreadable};
use super::paths::{Home, is_image};
use super::seen::Seen;
use super::storage;

const NARROWEST: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Endings {
    Lf,
    Crlf,
    Mixed,
}

impl Endings {
    pub fn of(text: &str) -> Self {
        match text.matches("\r\n").count() {
            0 => Self::Lf,
            crlf if crlf == text.matches('\n').count() => Self::Crlf,
            _ => Self::Mixed,
        }
    }
}

pub fn read(home: &Home, seen: &Seen, wanted: &ReadArguments) -> Outcome<Vec<ToolContent>> {
    if wanted.offset == Some(0) {
        return Err(invalid("offset counts lines from 1; give 1 or more, or leave it out"));
    }

    let path = home.resolve(&wanted.path);
    let shown = path.to_string_lossy();
    if (is_image(&path) || is_image(Path::new(&wanted.path)))
        && let Some(image) = read_image(&path, &shown)?
    {
        return Ok(image);
    }

    let text = storage::read(&path, MOST_TEXT_BYTES)
        .and_then(storage::Contents::text)
        .map_err(|error| unreadable(&shown, &error))?;
    seen.saw(&path, text.as_bytes());

    let first = wanted.offset.unwrap_or(1);
    let limit = wanted.limit.unwrap_or(MOST_LINES).min(MOST_LINES);
    Ok(vec![ToolContent::text(show(&text, first, limit, &shown))])
}

fn read_image(path: &Path, shown: &str) -> Outcome<Option<Vec<ToolContent>>> {
    let contents = storage::read(path, MOST_IMAGE_BYTES).map_err(|error| unreadable(shown, &error))?;
    let Some((media_type, name)) = image_type(&contents.bytes) else {
        return Ok(None);
    };
    if contents.size > MOST_IMAGE_BYTES {
        return Err(invalid(format!(
            "{shown}: it is an image of {} KB, more than the {} KB a provider takes",
            contents.size.div_ceil(1024),
            MOST_IMAGE_BYTES / 1024
        )));
    }

    let size = contents.size.div_ceil(1024);
    let image = Image::base64(media_type, BASE64_STANDARD.encode(&contents.bytes));
    let description = ToolContent::text(format!("{shown}: a {name} image of {size} KB"));
    Ok(Some(vec![description, ToolContent::Image(image)]))
}

fn image_type(bytes: &[u8]) -> Option<(ImageType, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some((ImageType::Png, "PNG"))
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some((ImageType::Jpeg, "JPEG"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some((ImageType::Gif, "GIF"))
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some((ImageType::Webp, "WebP"))
    } else {
        None
    }
}

fn show(text: &str, first: usize, limit: usize, path: &str) -> String {
    let total = text.lines().count();
    let asked: Vec<_> = text.lines().skip(first - 1).take(limit).collect();
    let width = width(&asked);
    let mut out = String::new();
    let mut shown = 0;
    let mut cut = 0;
    let mut first_cut = None;

    for (line, number) in asked.iter().zip(first..) {
        let excerpt = excerpt(line, None, width);
        let marked = excerpt.marked();
        if shown > 0 && out.len() + marked.len() + 1 > MOST_OUTPUT_BYTES {
            break;
        }

        out += &marked;
        out.push('\n');
        shown += 1;
        if excerpt.is_cut() {
            cut += 1;
            first_cut = first_cut.or(Some((number, excerpt.kept.len(), line.len())));
        }
    }

    if let Some((number, kept, bytes)) = first_cut {
        let lines = if cut == 1 { "line was" } else { "lines were" };
        out += &format!("[{cut} {lines} cut at {width} characters");
        if width < LONGEST_LINE {
            let size = MOST_OUTPUT_BYTES / 1024;
            out += &format!(" to fit {size} KB; a smaller limit shows more of each");
        }
        if let Some(path) = shell_path(path) {
            out += &read_on(Source { path: &path, line: number }, cut, kept, bytes);
        }
        out += "]\n";
    }

    let last = first - 1 + shown;
    if last < total {
        let reason = if shown < asked.len() {
            format!(", as this read reached its {} KB", MOST_OUTPUT_BYTES / 1024)
        } else {
            String::new()
        };
        out += &format!("[{} more lines; read on with offset {}{reason}]\n", total - last, last + 1);
    }

    out += match Endings::of(text) {
        Endings::Lf => "",
        Endings::Crlf => "[CRLF line endings; edit keeps them]\n",
        Endings::Mixed => "[mixed line endings: some lines end in CRLF, the others in LF]\n",
    };
    if total == 0 {
        out += "[empty file]\n";
    } else if first > total {
        out += &format!("[offset {first} is past the end: the file has {total} lines]\n");
    }

    out
}

fn read_on(source: Source<'_>, cut: usize, kept: usize, bytes: usize) -> String {
    let number = source.line;
    let which = if cut == 1 { format!("line {number}") } else { format!("the first, line {number},") };
    let to = bytes.min(kept + CHUNK_BYTES);
    let next = if to < bytes {
        let end = bytes.min(to + CHUNK_BYTES);
        format!("the next {CHUNK_BYTES} bytes, and `cut -b {}-{end}` the ones after", to + 1)
    } else {
        format!("the remaining {} bytes", to - kept)
    };

    format!(
        "; {which} shows {kept} of its {bytes} bytes: in `shell`, {} shows {next}",
        line_bytes(source, kept + 1, to)
    )
}

fn width(asked: &[&str]) -> usize {
    let size = |width: usize| -> usize {
        let taken = |line: &&str| {
            let excerpt = excerpt(line, None, width);
            excerpt.kept.len() + if excerpt.is_cut() { CUT_MARK.len() } else { 0 } + 1
        };
        asked.iter().map(taken).sum()
    };

    if size(LONGEST_LINE) <= MOST_OUTPUT_BYTES {
        return LONGEST_LINE;
    }
    if size(NARROWEST) > MOST_OUTPUT_BYTES {
        let long = asked.iter().filter(|line| line.chars().nth(NARROWEST).is_some()).count();
        return if long * 2 > asked.len() { NARROWEST } else { LONGEST_LINE };
    }

    let (mut fits, mut exceeds) = (NARROWEST, LONGEST_LINE);
    while exceeds - fits > 1 {
        let middle = usize::midpoint(fits, exceeds);
        if size(middle) <= MOST_OUTPUT_BYTES {
            fits = middle;
        } else {
            exceeds = middle;
        }
    }
    fits
}
