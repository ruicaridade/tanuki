mod changes;
mod comments;
mod properties;
mod quotes;
mod writer;

use roxmltree::Node;

use crate::documents::Extract;
use crate::documents::marks::join_filled;
use crate::documents::office::docx::comments::read_comments;
use crate::documents::office::docx::writer::DocxWriter;
use crate::documents::office::package::OfficePackage;
use crate::documents::office::xml::{Name, child, local_name, named};
use crate::errors::FormatError;

pub const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

const DOCUMENT: &str = "word/document.xml";

pub fn read_docx(data: Vec<u8>) -> Result<Extract, FormatError> {
    let package = OfficePackage::open(&data)?;
    drop(data);

    let document = package.xml(DOCUMENT)?;
    let mut writer = DocxWriter::default();
    let mut headers = Vec::new();
    let mut footers = Vec::new();

    for relationship in package.relationships(DOCUMENT)?.into_values() {
        let (label, margins) = match relationship.kind.rsplit('/').next() {
            Some("header") => ("Header", &mut headers),
            Some("footer") => ("Footer", &mut footers),
            _ => continue,
        };
        let text = writer.text(package.xml(&relationship.target)?.root_element());
        let section = format!("{label}:\n{text}");

        if !text.is_empty() && !margins.contains(&section) {
            margins.push(section);
        }
    }

    let body = child(document.root_element(), (WORD, "body")).map(|body| writer.text(body));
    let footnotes = read_notes(&package, &mut writer, "footnote", "")?;
    let endnotes = read_notes(&package, &mut writer, "endnote", "e")?;
    let sections = headers.into_iter().chain(body).chain(footers).chain([footnotes, endnotes]);
    let text = join_filled(sections, "\n\n");

    Ok(Extract::new("word document", text).with_comments(read_comments(&package, &writer.quotes)?))
}

fn read_notes(
    package: &OfficePackage,
    writer: &mut DocxWriter,
    kind: &'static str,
    prefix: &str,
) -> Result<String, FormatError> {
    let Some(document) = package.find_xml(&format!("word/{kind}s.xml"))? else {
        return Ok(String::new());
    };

    let notes = named(document.root_element(), (WORD, kind)).filter(|note| {
        let kind = note.attribute((WORD, "type"));
        !matches!(kind, Some("separator" | "continuationSeparator" | "continuationNotice"))
    });
    let lines = notes.map(|note| {
        let id = note.attribute((WORD, "id")).unwrap_or_default();
        format!("[^{prefix}{id}]: {}", writer.text(note))
    });
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

pub fn word<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    local_name(node, WORD)
}

fn attribute<'a>(node: Node<'a, '_>, name: &'static str) -> Option<&'a str> {
    node.attribute((WORD, name) as Name)
}

fn part<'a, 'input>(node: Node<'a, 'input>, name: &'static str) -> Option<Node<'a, 'input>> {
    child(node, (WORD, name))
}
