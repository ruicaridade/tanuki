mod cells;
mod comments;
mod revisions;

use roxmltree::Node;

use crate::documents::Extract;
use crate::documents::budget::Budget;
use crate::documents::grid::{Grid, render_grid};
use crate::documents::office::package::OfficePackage;
use crate::documents::office::xlsx::cells::{Cells, position};
use crate::documents::office::xlsx::comments::{THREADED_COMMENTS, read_comments};
use crate::documents::office::xlsx::revisions::read_revisions;
use crate::documents::office::xml::{RELATIONSHIP_ID, label, labels, named};
use crate::errors::FormatError;

const SHEETS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const WORKBOOK: &str = "xl/workbook.xml";
const TEXT_LIMIT: usize = 100_000_000;

pub fn read_xlsx(data: Vec<u8>) -> Result<Extract, FormatError> {
    let package = OfficePackage::open(&data)?;
    drop(data);

    let workbook = package.xml(WORKBOOK)?;
    let relationships = package.relationships(WORKBOOK)?;
    let budget = Budget::new(TEXT_LIMIT, "its cells come to more than 100 MB of text");
    let cells = Cells::read(&package, &budget)?;
    let persons = package.find_xml("xl/persons/person.xml")?;
    let persons = persons
        .map(|document| labels(document.root_element(), (THREADED_COMMENTS, "person"), "id", "displayName"))
        .unwrap_or_default();
    let mut sections = Vec::new();
    let mut comments = Vec::new();

    for sheet in named(workbook.root_element(), (SHEETS, "sheet")) {
        let Some(relationship) = sheet.attribute(RELATIONSHIP_ID).and_then(|id| relationships.get(id)) else {
            continue;
        };
        let title = label(sheet.attribute("name").unwrap_or_default());
        let document = package.xml(&relationship.target)?;

        sections.push(render_grid(&title, &read_grid(document.root_element(), &cells)?, &budget)?);
        comments.extend(read_comments(&package, &relationship.target, &title, &persons)?);
    }

    let titles = labels(workbook.root_element(), (SHEETS, "sheet"), "sheetId", "name");
    let mut revisions = Vec::new();

    for relationship in relationships.values().filter(|found| found.kind.ends_with("/revisionHeaders")) {
        revisions.extend(read_revisions(&package, &relationship.target, &titles, &cells)?);
    }

    if !revisions.is_empty() {
        sections.push(format!("## Tracked changes\n{}", revisions.join("\n")));
    }

    Ok(Extract::new("excel workbook", sections.join("\n\n")).with_comments(comments))
}

fn read_grid(sheet: Node, cells: &Cells) -> Result<Grid, FormatError> {
    let mut grid = Grid::new();

    for cell in named(sheet, (SHEETS, "c")) {
        let value = cells.value(cell)?;

        if let Some(position) = cell.attribute("r").and_then(position)
            && !value.is_empty()
        {
            grid.insert(position, value);
        }
    }

    Ok(grid)
}
