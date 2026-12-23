use std::collections::BTreeMap;
use std::iter::once;

use csv::WriterBuilder;

use crate::documents::budget::Budget;
use crate::errors::FormatError;

pub type Grid = BTreeMap<(usize, usize), String>;

pub fn cell_name(row: usize, column: usize) -> String {
    format!("{}{}", column_name(column), row + 1)
}

fn column_name(index: usize) -> String {
    let letter = char::from(b'A' + (index % 26) as u8);

    match index / 26 {
        0 => letter.to_string(),
        rest => format!("{}{letter}", column_name(rest - 1)),
    }
}

pub fn render_grid(title: &str, grid: &Grid, budget: &Budget) -> Result<String, FormatError> {
    let Some(width) = grid.keys().map(|(_, column)| column + 1).max() else {
        return Ok(format!("## Sheet: {title}\n(empty)"));
    };

    budget.spend(width)?;
    let mut writer = WriterBuilder::new().flexible(true).from_writer(Vec::new());
    writer.write_record(once(String::new()).chain((0..width).map(column_name)))?;

    let cells: Vec<_> = grid.iter().collect();

    for line in cells.chunk_by(|((row, _), _), ((next, _), _)| row == next) {
        let mut position = 0;

        for ((row, column), text) in line {
            if position == 0 {
                writer.write_field((row + 1).to_string())?;
            }

            budget.spend(column - position)?;

            for _ in position..*column {
                writer.write_field("")?;
            }

            writer.write_field(text)?;
            position = column + 1;
        }

        writer.write_record(None::<&[u8]>)?;
    }

    let written = writer.into_inner().map_err(|error| error.into_error())?;
    Ok(format!("## Sheet: {title}\n{}", String::from_utf8_lossy(&written).trim_end()))
}
