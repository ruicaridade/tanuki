use serde::Deserialize;
use tanuki::prelude::*;

use crate::errors::GoogleError;
use crate::google::Google;
use crate::google::client::TRANSFER_TIMEOUT;

const SHEET_FIELDS: &str =
    "sheets(properties(title),data(startRow,startColumn,rowData(values(formattedValue,note))))";

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Spreadsheet {
    pub sheets: Vec<Sheet>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Sheet {
    pub properties: SheetProperties,
    pub data: Vec<GridData>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SheetProperties {
    pub title: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GridData {
    pub start_row: usize,
    pub start_column: usize,
    pub row_data: Vec<RowData>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct RowData {
    pub values: Vec<CellData>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CellData {
    pub formatted_value: String,
    pub note: String,
}

impl Google {
    pub async fn get_spreadsheet(&self, file_id: &str) -> Result<Spreadsheet, GoogleError> {
        let request = self
            .get(format!("{}/v4/spreadsheets/{file_id}", self.endpoints.spreadsheets))
            .query(&[("includeGridData", "true"), ("fields", SHEET_FIELDS)]);
        self.fetch(request.timeout(TRANSFER_TIMEOUT)).await
    }
}
