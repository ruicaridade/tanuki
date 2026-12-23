use std::collections::HashMap;

use roxmltree::Node;

use crate::documents::marks::tag;
use crate::documents::office::package::OfficePackage;
use crate::documents::office::xlsx::SHEETS;
use crate::documents::office::xlsx::cells::{Cells, formula};
use crate::documents::office::xml::{RELATIONSHIP_ID, child, elements, label, local_name, named};
use crate::errors::FormatError;

pub fn read_revisions(
    package: &OfficePackage,
    part: &str,
    titles: &HashMap<String, String>,
    cells: &Cells,
) -> Result<Vec<String>, FormatError> {
    let headers = package.xml(part)?;
    let logs = package.relationships(part)?;
    let mut lines = Vec::new();

    for header in named(headers.root_element(), (SHEETS, "header")) {
        let Some(log) = header.attribute(RELATIONSHIP_ID).and_then(|id| logs.get(id)) else {
            continue;
        };
        let session = Session {
            author: header.attribute("userName").map(label),
            date: header.attribute("dateTime").map(label),
            titles,
            cells,
        };
        let log = package.xml(&log.target)?;

        for revision in elements(log.root_element()) {
            session.write_lines(revision, 0, &mut lines)?;
        }
    }

    Ok(lines)
}

struct Session<'a> {
    author: Option<String>,
    date: Option<String>,
    titles: &'a HashMap<String, String>,
    cells: &'a Cells<'a>,
}

impl Session<'_> {
    fn write_lines(&self, revision: Node, depth: usize, lines: &mut Vec<String>) -> Result<(), FormatError> {
        let line = self.describe(revision)?;
        lines.push(format!("{}- {line}", "  ".repeat(depth)));

        for nested in elements(revision).filter(|node| is_revision(*node)) {
            self.write_lines(nested, depth + 1, lines)?;
        }

        Ok(())
    }

    fn describe(&self, revision: Node) -> Result<String, FormatError> {
        let value = |name| revision.attribute(name).unwrap_or_default();
        let part = |name| child(revision, (SHEETS, name));
        let sheet = self.title(value("sId"));

        Ok(match local_name(revision, SHEETS).unwrap_or_default() {
            "rcc" => {
                let (old, new) = (part("oc"), part("nc"));
                let reference = new.or(old).and_then(|cell| cell.attribute("r")).unwrap_or_default();
                let (before, after) = (self.cells.revised_value(old)?, self.cells.revised_value(new)?);
                format!("{sheet}!{reference}: {}", self.replaced(&before, &after))
            }
            "rsnm" => format!("sheet renamed {}", self.replaced(value("oldName"), value("newName"))),
            "rdn" => {
                let (before, after) = (formula(part("oldFormula")), formula(part("formula")));
                format!("name {}: {}", value("name"), self.replaced(&before, &after))
            }
            "rcmt" => {
                let sheet = self.title(value("sheetId"));
                let kind = if value("action") == "delete" { "del" } else { "ins" };
                let author = revision.attribute("author").unwrap_or("someone");
                format!("{sheet}!{}: {}", value("cell"), self.mark(kind, &format!("comment by {author}")))
            }
            "rrc" if let Some((kind, noun)) = row_action(value("action")) => {
                format!("{sheet}: {}", self.mark(kind, &format!("{noun} {}", value("ref"))))
            }
            "ris" => self.mark("ins", &format!("sheet {}", value("name"))),
            "rm" => {
                let moved = format!("{} to {}", value("source"), value("destination"));
                format!("{sheet}: {}", self.write_mark("ins", &moved, Some("true")))
            }
            "rfmt" => format!("{sheet}: {}", self.mark("format", value("sqref"))),
            _ => {
                let unknown = format!("a change Tanuki can't show ({})", revision.tag_name().name());
                if revision.has_attribute("sId") { format!("{sheet}: {unknown}") } else { unknown }
            }
        })
    }

    fn title(&self, id: &str) -> String {
        self.titles.get(id).cloned().unwrap_or_else(|| format!("sheet {id}"))
    }

    fn replaced(&self, before: &str, after: &str) -> String {
        self.mark("del", before) + &self.mark("ins", after)
    }

    fn mark(&self, kind: &str, inner: &str) -> String {
        self.write_mark(kind, inner, None)
    }

    fn write_mark(&self, kind: &str, inner: &str, moved: Option<&str>) -> String {
        if inner.is_empty() {
            return String::new();
        }

        let attributes =
            [("author", self.author.as_deref()), ("date", self.date.as_deref()), ("moved", moved)];
        tag(kind, attributes, inner)
    }
}

fn row_action(action: &str) -> Option<(&'static str, &'static str)> {
    match action {
        "insertRow" => Some(("ins", "row")),
        "deleteRow" => Some(("del", "row")),
        "insertCol" => Some(("ins", "column")),
        "deleteCol" => Some(("del", "column")),
        _ => None,
    }
}

fn is_revision(node: Node) -> bool {
    let kinds = ["rcc", "rrc", "rm", "ris", "rsnm", "rfmt", "rdn", "rcmt", "rcv", "rqt", "rcft", "raf"];
    local_name(node, SHEETS).is_some_and(|name| kinds.contains(&name))
}
