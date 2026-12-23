use roxmltree::Node;

use crate::documents::budget::Budget;
use crate::documents::office::package::OfficePackage;
use crate::documents::office::xlsx::SHEETS;
use crate::documents::office::xml::{child, elements, joined_text, named, text};
use crate::errors::FormatError;

pub struct Cells<'a> {
    shared: Vec<String>,
    budget: &'a Budget,
}

impl<'a> Cells<'a> {
    pub fn read(package: &OfficePackage, budget: &'a Budget) -> Result<Self, FormatError> {
        let document = package.find_xml("xl/sharedStrings.xml")?;
        let items = document.iter().flat_map(|document| named(document.root_element(), (SHEETS, "si")));

        Ok(Self { shared: items.map(shared_string).collect(), budget })
    }

    pub fn value(&self, cell: Node) -> Result<String, FormatError> {
        let value = self.find_value(cell);
        self.budget.spend(value.len())?;
        Ok(value)
    }

    pub fn revised_value(&self, cell: Option<Node>) -> Result<String, FormatError> {
        let Some(cell) = cell else {
            return Ok(String::new());
        };
        let value = self.value(cell)?;
        let formula = formula(child(cell, (SHEETS, "f")));

        Ok(match (formula.as_str(), value.as_str()) {
            ("", _) => value,
            (_, "") => formula,
            _ => format!("{formula} (shows {value})"),
        })
    }

    fn find_value(&self, cell: Node) -> String {
        let value = child(cell, (SHEETS, "v"));
        let raw = value.map(text).unwrap_or_default();

        match cell.attribute("t") {
            Some("s") => {
                let shared = raw.parse::<usize>().ok().and_then(|index| self.shared.get(index));
                shared.cloned().unwrap_or_default()
            }
            Some("inlineStr") => joined_text(cell, (SHEETS, "t")),
            _ if value.is_none() => formula(child(cell, (SHEETS, "f"))),
            Some("b") => if raw == "1" { "TRUE" } else { "FALSE" }.to_owned(),
            _ => raw,
        }
    }
}

pub fn formula(node: Option<Node>) -> String {
    match node.map(text).unwrap_or_default().as_str() {
        "" => String::new(),
        formula => format!("={}", formula.strip_prefix('=').unwrap_or(formula)),
    }
}

pub fn position(reference: &str) -> Option<(usize, usize)> {
    let split = reference.find(|character: char| !character.is_ascii_uppercase())?;
    let (letters, row) = reference.split_at(split);

    if !(1..=3).contains(&letters.len()) || row.len() > 7 {
        return None;
    }

    let column = letters.bytes().fold(0, |column, letter| column * 26 + usize::from(letter - b'A') + 1);
    Some((row.parse::<usize>().ok()?.checked_sub(1)?, column - 1))
}

fn shared_string(item: Node) -> String {
    if let Some(plain) = child(item, (SHEETS, "t")) {
        return text(plain);
    }

    let runs = elements(item).filter(|run| run.has_tag_name((SHEETS, "r")));
    runs.filter_map(|run| child(run, (SHEETS, "t"))).map(text).collect()
}
