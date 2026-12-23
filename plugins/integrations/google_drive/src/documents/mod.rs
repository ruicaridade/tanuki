mod budget;
mod google;
mod grid;
mod marks;
mod office;
mod pdf;

use crate::errors::FormatError;
use crate::schema::GoogleDriveComment;

pub use google::{read_document, read_presentation, read_spreadsheet};
pub use office::{DOCX_TYPE, PPTX_TYPE, XLSX_TYPE, edit_docx};

pub const PDF_TYPE: &str = "application/pdf";

pub type Parser = fn(Vec<u8>) -> Result<Extract, FormatError>;

#[derive(Debug)]
pub struct Extract {
    pub format: String,
    pub text: String,
    pub comments: Vec<GoogleDriveComment>,
    pub notices: Vec<String>,
}

impl Extract {
    pub fn new(format: impl Into<String>, text: impl Into<String>) -> Self {
        Self { format: format.into(), text: text.into(), comments: Vec::new(), notices: Vec::new() }
    }

    pub fn with_comments(self, comments: Vec<GoogleDriveComment>) -> Self {
        Self { comments, ..self }
    }

    pub fn noticed(mut self, notice: impl Into<String>) -> Self {
        self.notices.push(notice.into());
        self
    }
}

pub fn parser(mime_type: &str) -> Option<Parser> {
    match mime_type {
        DOCX_TYPE => Some(office::read_docx),
        XLSX_TYPE => Some(office::read_xlsx),
        PPTX_TYPE => Some(office::read_pptx),
        PDF_TYPE => Some(pdf::read_pdf),
        _ => None,
    }
}
