use std::collections::HashMap;
use std::io::{Cursor, Read};

use indexmap::IndexMap;
use roxmltree::{Document, ParsingOptions};
use zip::ZipArchive;

use crate::documents::budget::Budget;
use crate::documents::office::guard::check_shape;
use crate::documents::office::xml::named;
use crate::errors::FormatError;

const PART_LIMIT: usize = 50_000_000;
const PACKAGE_LIMIT: usize = 200_000_000;
const NODE_LIMIT: u32 = 5_000_000;
const TOO_LARGE: &str = "it unpacks to more than 200 MB";

const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const STRICT_NAMESPACES: [(&str, &str); 5] = [
    (
        "http://purl.oclc.org/ooxml/wordprocessingml/main",
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    ),
    (
        "http://purl.oclc.org/ooxml/spreadsheetml/main",
        "http://schemas.openxmlformats.org/spreadsheetml/2006/main",
    ),
    (
        "http://purl.oclc.org/ooxml/presentationml/main",
        "http://schemas.openxmlformats.org/presentationml/2006/main",
    ),
    ("http://purl.oclc.org/ooxml/drawingml/main", "http://schemas.openxmlformats.org/drawingml/2006/main"),
    (
        "http://purl.oclc.org/ooxml/officeDocument/relationships",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    ),
];

pub struct Relationship {
    pub kind: String,
    pub target: String,
}

pub struct OfficePackage {
    parts: HashMap<String, String>,
    unparsed: Budget,
}

impl OfficePackage {
    pub fn open(data: &[u8]) -> Result<Self, FormatError> {
        let mut archive = ZipArchive::new(Cursor::new(data))?;

        if archive.decompressed_size().is_some_and(|size| size > PACKAGE_LIMIT as u128) {
            return Err(FormatError::new(TOO_LARGE));
        }

        let names: Vec<String> = archive
            .file_names()
            .flatten()
            .filter(|name| name.ends_with(".xml") || name.ends_with(".rels"))
            .map(String::from)
            .collect();
        let packed = Budget::new(PACKAGE_LIMIT, TOO_LARGE);
        let mut parts = HashMap::new();

        for name in names {
            let source = read_part(&mut archive, &name)?;
            packed.spend(source.len())?;
            parts.insert(name, transitional(source));
        }

        Ok(Self { parts, unparsed: Budget::new(PACKAGE_LIMIT, TOO_LARGE) })
    }

    pub fn xml(&self, name: &str) -> Result<Document<'_>, FormatError> {
        self.find_xml(name)?.ok_or_else(|| FormatError::new(format!("it has no {name}")))
    }

    pub fn find_xml(&self, name: &str) -> Result<Option<Document<'_>>, FormatError> {
        let Some(source) = self.parts.get(name) else {
            return Ok(None);
        };

        self.unparsed.spend(source.len())?;
        parse_part(name, source).map(Some)
    }

    pub fn relationships(&self, part: &str) -> Result<IndexMap<String, Relationship>, FormatError> {
        let (directory, name) = part.rsplit_once('/').unwrap_or(("", part));

        let Some(document) = self.find_xml(&format!("{directory}/_rels/{name}.rels"))? else {
            return Ok(IndexMap::new());
        };

        let found = named(document.root_element(), (RELATIONSHIPS, "Relationship")).filter_map(|node| {
            let internal = node.attribute("TargetMode") != Some("External");
            let target = resolve(directory, node.attribute("Target").filter(|_| internal)?);
            let kind = node.attribute("Type").unwrap_or_default().to_owned();
            Some((node.attribute("Id")?.to_owned(), Relationship { kind, target }))
        });
        Ok(found.collect())
    }
}

pub fn read_part(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<String, FormatError> {
    let mut data = Vec::new();
    archive.by_name(name)?.take(PART_LIMIT as u64 + 1).read_to_end(&mut data)?;

    if data.len() > PART_LIMIT {
        return Err(FormatError::new(format!("{name} is larger than 50 MB")));
    }

    String::from_utf8(data).map_err(|_| FormatError::new(format!("{name} isn't UTF-8 text")))
}

pub fn parse_part<'a>(name: &str, source: &'a str) -> Result<Document<'a>, FormatError> {
    check_shape(name, source)?;

    let options = ParsingOptions { nodes_limit: NODE_LIMIT, ..ParsingOptions::default() };
    Ok(Document::parse_with_options(source, options)?)
}

fn transitional(source: String) -> String {
    if !source.contains("http://purl.oclc.org/ooxml/") {
        return source;
    }

    STRICT_NAMESPACES.into_iter().fold(source, |source, (strict, transitional)| {
        source.replace(&format!("\"{strict}\""), &format!("\"{transitional}\""))
    })
}

fn resolve(directory: &str, target: &str) -> String {
    let from = if target.starts_with('/') { "" } else { directory };
    let mut path = Vec::new();

    for segment in from.split('/').chain(target.split('/')) {
        match segment {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            segment => path.push(segment),
        }
    }

    path.join("/")
}
