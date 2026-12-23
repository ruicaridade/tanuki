use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::iter::once;
use std::ops::{Range, RangeFrom};

use chrono::{SecondsFormat, Utc};
use quick_xml::escape::escape;
use roxmltree::{Document, Node};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::documents::office::docx::{WORD, read_docx, word};
use crate::documents::office::package::{parse_part, read_part};
use crate::documents::office::xml::{elements, joined_text, named};
use crate::errors::FormatError;
use crate::schema::{WordEdit, WordReplacement};

const PARTS_LIMIT: usize = 6_000_000;
const PACKAGE_LIMIT: u64 = 50_000_000;
const REPLACEMENT_LIMIT: usize = 200_000;

pub fn edit_docx(data: &[u8], edit: &WordEdit, author: &str) -> Result<Vec<u8>, FormatError> {
    let added =
        edit.replacements.iter().map(|change| change.occurrences * (change.replace.chars().count() + 1));

    if added.sum::<usize>() > REPLACEMENT_LIMIT {
        return Err(FormatError::new("split the replacements into smaller batches"));
    }

    let mut archive = ZipArchive::new(Cursor::new(data))?;
    let sources = read_sources(&mut archive)?;
    let documents = parse_sources(&sources)?;
    let revised = Editor::new(&documents, edit, author).edit(&documents)?;

    let written = write_package(archive, &revised)?;
    read_docx(written.clone()).map_err(|_| FormatError::new("could not verify the edited Word file"))?;
    Ok(written)
}

fn read_sources(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<Vec<(String, String)>, FormatError> {
    let names: Vec<String> = archive.file_names().flatten().map(String::from).collect();

    if archive.has_duplicate_names() || names.iter().any(|name| name.starts_with("_xmlsignatures/")) {
        return Err(FormatError::new("signed files or duplicate parts cannot be edited"));
    }

    let mut unpacked = 0;

    for index in 0..archive.len() {
        unpacked += archive.by_index_raw(index)?.size();
    }

    let mut sources = Vec::new();
    let mut size = 0;

    for name in names.into_iter().filter(|name| holds_text(name)) {
        let source = read_part(archive, &name)?;
        size += source.len();
        sources.push((name, source));
    }

    if size > PARTS_LIMIT || unpacked > PACKAGE_LIMIT {
        return Err(FormatError::new("document too large for tracked editing"));
    }

    Ok(sources)
}

fn holds_text(name: &str) -> bool {
    let Some(name) = name.strip_prefix("word/").and_then(|name| name.strip_suffix(".xml")) else {
        return false;
    };
    let numbered = ["header", "footer"]
        .iter()
        .filter_map(|kind| name.strip_prefix(kind))
        .any(|number| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()));

    numbered || matches!(name, "document" | "footnotes" | "endnotes")
}

fn parse_sources(sources: &[(String, String)]) -> Result<Vec<(&str, Document<'_>)>, FormatError> {
    let mut documents = Vec::new();

    for (name, source) in sources {
        documents.push((name.as_str(), parse_part(name, source)?));
    }

    let standard = documents
        .iter()
        .all(|(_, document)| document.root_element().lookup_namespace_uri(Some("w")) == Some(WORD));

    if !standard || !documents.iter().any(|(name, _)| *name == "word/document.xml") {
        return Err(FormatError::new("expected a standard Word document"));
    }

    Ok(documents)
}

fn write_package(
    mut archive: ZipArchive<Cursor<&[u8]>>,
    revised: &HashMap<String, String>,
) -> Result<Vec<u8>, FormatError> {
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));

    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index)?;

        match entry.name().ok().and_then(|name| revised.get_key_value(name.as_ref())) {
            Some((name, source)) => {
                output.start_file(name.as_str(), SimpleFileOptions::default())?;
                output.write_all(source.as_bytes())?;
            }
            None => output.raw_copy_file(entry)?,
        }
    }

    Ok(output.finish()?.into_inner())
}

struct Editor<'a> {
    edit: &'a WordEdit,
    author: &'a str,
    ids: RangeFrom<u64>,
    matches: Vec<usize>,
}

struct Change<'a> {
    range: Range<usize>,
    replacement: &'a WordReplacement,
}

impl<'a> Editor<'a> {
    fn new(documents: &[(&str, Document)], edit: &'a WordEdit, author: &'a str) -> Self {
        let ids = documents
            .iter()
            .flat_map(|(_, document)| document.descendants())
            .filter_map(|node| node.attribute((WORD, "id"))?.parse::<u32>().ok());
        let highest = ids.max().unwrap_or(0);

        Self { edit, author, ids: u64::from(highest) + 1.., matches: vec![0; edit.replacements.len()] }
    }

    fn edit(mut self, documents: &[(&str, Document)]) -> Result<HashMap<String, String>, FormatError> {
        let mut revised = HashMap::new();

        for (name, document) in documents {
            if let Some(source) = self.edit_document(document)? {
                revised.insert((*name).to_owned(), source);
            }
        }

        for (index, (change, found)) in self.edit.replacements.iter().zip(&self.matches).enumerate() {
            if *found != change.occurrences {
                let (number, expected) = (index + 1, change.occurrences);
                return Err(FormatError::new(format!(
                    "edit {number} expected {expected} matches, found {found}"
                )));
            }
        }

        Ok(revised)
    }

    fn edit_document(&mut self, document: &Document) -> Result<Option<String>, FormatError> {
        let source = document.input_text();
        let mut revised = String::new();
        let mut copied = 0;
        let mut passages: Vec<_> = passages(document).collect();
        passages.sort_by_key(|passage| passage.range().start);

        for passage in passages {
            let changes = self.find_changes(&passage.text())?;

            if changes.is_empty() {
                continue;
            }

            let range = passage.range();
            revised.push_str(&source[copied..range.start]);
            revised.push_str(&self.rewrite(&passage, &changes));
            copied = range.end;
        }

        if copied == 0 {
            return Ok(None);
        }

        revised.push_str(&source[copied..]);
        Ok(Some(revised))
    }

    fn find_changes(&mut self, text: &str) -> Result<Vec<Change<'a>>, FormatError> {
        let mut changes = Vec::new();

        for (index, replacement) in self.edit.replacements.iter().enumerate() {
            for (start, found) in text.match_indices(&replacement.find) {
                self.matches[index] += 1;

                if self.matches[index] > replacement.occurrences {
                    let number = index + 1;
                    return Err(FormatError::new(format!(
                        "edit {number} matches too often, specify more context"
                    )));
                }

                changes.push(Change { range: start..start + found.len(), replacement });
            }
        }

        changes.sort_by_key(|change| change.range.start);

        if changes.windows(2).any(|pair| pair[1].range.start < pair[0].range.end) {
            return Err(FormatError::new("replacement ranges overlap"));
        }

        Ok(changes)
    }

    fn rewrite(&mut self, passage: &Passage, changes: &[Change]) -> String {
        let mut written = String::new();
        let mut kept = 0;

        for Change { range, replacement } in changes {
            written.push_str(&passage.write("t", kept..range.start));

            if self.edit.tracked {
                written.push_str(&self.revision("del", &passage.write("delText", range.clone())));
            }

            if !replacement.replace.is_empty() {
                let added = passage.run_at(range.start).write("t", &replacement.replace);
                written.push_str(&if self.edit.tracked { self.revision("ins", &added) } else { added });
            }

            kept = range.end;
        }

        written + &passage.write("t", kept..usize::MAX)
    }

    fn revision(&mut self, kind: &str, runs: &str) -> String {
        let id = self.ids.next().unwrap_or_default();
        let author = escape(self.author);
        let date = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);

        format!("<w:{kind} w:id=\"{id}\" w:author=\"{author}\" w:date=\"{date}\">{runs}</w:{kind}>")
    }
}

struct Passage<'a> {
    runs: Vec<Run<'a>>,
}

struct Run<'a> {
    range: Range<usize>,
    start: usize,
    text: String,
    opening: &'a str,
    properties: String,
}

fn passages<'a>(document: &'a Document) -> impl Iterator<Item = Passage<'a>> {
    let paragraphs = named(document.root_element(), (WORD, "p")).filter(|paragraph| {
        !paragraph.descendants().any(|node| matches!(word(node), Some("fldChar" | "instrText")))
    });

    paragraphs.flat_map(|paragraph| {
        let runs: Vec<_> = elements(paragraph)
            .map(|node| Run::read(node, document.input_text()))
            .chain(once(None))
            .collect();
        let mut passages = Vec::new();
        let mut current = Passage { runs: Vec::new() };

        for run in runs {
            match run {
                Some(run) => current.push(run),
                None if current.runs.is_empty() => {}
                None => passages.push(std::mem::replace(&mut current, Passage { runs: Vec::new() })),
            }
        }

        passages
    })
}

impl<'a> Passage<'a> {
    fn push(&mut self, run: Run<'a>) {
        let start = self.runs.last().map_or(0, Run::end);
        self.runs.push(Run { start, ..run });
    }

    fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    fn range(&self) -> Range<usize> {
        self.runs[0].range.start..self.runs[self.runs.len() - 1].range.end
    }

    fn run_at(&self, position: usize) -> &Run<'a> {
        let index = self.runs.partition_point(|run| run.end() <= position);
        &self.runs[index]
    }

    fn write(&self, kind: &str, range: Range<usize>) -> String {
        let touched = self.runs.iter().filter(|run| run.start < range.end && run.end() > range.start);
        let written = touched.map(|run| {
            let start = range.start.saturating_sub(run.start);
            let end = (range.end - run.start).min(run.text.len());
            run.write(kind, &run.text[start..end])
        });
        written.collect()
    }
}

impl<'a> Run<'a> {
    fn read(node: Node<'a, 'a>, source: &'a str) -> Option<Self> {
        let range = node.range();
        let opening = &source[range.start..node.first_child()?.range().start];
        let is_plain = elements(node).all(|child| matches!(word(child), Some("rPr" | "t")));
        let text = joined_text(node, (WORD, "t"));

        if word(node) != Some("r") || !opening.starts_with("<w:r") || !is_plain || text.is_empty() {
            return None;
        }

        let properties = elements(node).filter(|child| word(*child) == Some("rPr"));
        let properties = properties.map(|child| &source[child.range()]).collect();
        Some(Self { range, start: 0, text, opening, properties })
    }

    fn end(&self) -> usize {
        self.start + self.text.len()
    }

    fn write(&self, kind: &str, text: &str) -> String {
        let Self { opening, properties, .. } = self;
        format!("{opening}{properties}<w:{kind} xml:space=\"preserve\">{}</w:{kind}></w:r>", escape(text))
    }
}
