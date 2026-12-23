use crate::documents::Extract;
use crate::documents::budget::Budget;
use crate::documents::grid::{Grid, cell_name, render_grid};
use crate::errors::FormatError;
use crate::google::spreadsheets::{Sheet, Spreadsheet};
use crate::schema::{GoogleDriveComment, GoogleDriveCommentKind};

const BLANK_LIMIT: usize = 50_000_000;

pub fn read_spreadsheet(spreadsheet: Spreadsheet) -> Result<Extract, FormatError> {
    let budget = Budget::new(BLANK_LIMIT, "it's spread over too many empty cells");
    let mut sections = Vec::new();
    let mut comments = Vec::new();

    for sheet in spreadsheet.sheets {
        sections.push(read_sheet(sheet, &budget, &mut comments)?);
    }

    Ok(Extract::new("google spreadsheet", sections.join("\n\n")).with_comments(comments))
}

fn read_sheet(
    sheet: Sheet,
    budget: &Budget,
    comments: &mut Vec<GoogleDriveComment>,
) -> Result<String, FormatError> {
    let title = sheet.properties.title;
    let mut grid = Grid::new();

    for data in sheet.data {
        for (row, cells) in data.row_data.into_iter().enumerate() {
            for (column, cell) in cells.values.into_iter().enumerate() {
                let position = (data.start_row + row, data.start_column + column);

                if !cell.formatted_value.is_empty() {
                    grid.insert(position, cell.formatted_value);
                }

                if !cell.note.is_empty() {
                    comments.push(read_note(&title, position, cell.note));
                }
            }
        }
    }

    render_grid(&title, &grid, budget)
}

fn read_note(title: &str, (row, column): (usize, usize), text: String) -> GoogleDriveComment {
    let location = format!("{title}!{}", cell_name(row, column));
    let note = GoogleDriveComment::new(format!("note-{location}"), GoogleDriveCommentKind::Note, text);

    GoogleDriveComment { location: Some(location), ..note }
}
