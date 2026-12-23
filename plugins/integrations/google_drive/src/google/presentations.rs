use serde::Deserialize;
use tanuki::prelude::*;

use crate::errors::GoogleError;
use crate::google::Google;
use crate::google::client::TRANSFER_TIMEOUT;

const SLIDE_FIELDS: &str = "slides(pageElements,slideProperties(notesPage(pageElements,notesProperties)))";

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Presentation {
    pub slides: Vec<Slide>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Slide {
    pub page_elements: Vec<PageElement>,
    pub slide_properties: SlideProperties,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SlideProperties {
    pub notes_page: NotesPage,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NotesPage {
    pub page_elements: Vec<PageElement>,
    pub notes_properties: NotesProperties,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NotesProperties {
    pub speaker_notes_object_id: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PageElement {
    pub object_id: Option<String>,
    pub shape: Option<Shape>,
    pub table: Option<Table>,
    pub element_group: ElementGroup,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct ElementGroup {
    pub children: Vec<PageElement>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Shape {
    pub text: Text,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Text {
    pub text_elements: Vec<TextElement>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextElement {
    pub text_run: TextRun,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct TextRun {
    pub content: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Table {
    pub table_rows: Vec<TableRow>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TableRow {
    pub table_cells: Vec<Shape>,
}

impl Google {
    pub async fn get_presentation(&self, file_id: &str) -> Result<Presentation, GoogleError> {
        let request = self
            .get(format!("{}/v1/presentations/{file_id}", self.endpoints.presentations))
            .query(&[("fields", SLIDE_FIELDS)]);
        self.fetch(request.timeout(TRANSFER_TIMEOUT)).await
    }
}
