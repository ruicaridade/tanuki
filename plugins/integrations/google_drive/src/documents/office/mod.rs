mod docx;
mod guard;
mod package;
mod pptx;
mod word_edit;
mod xlsx;
mod xml;

pub use docx::read_docx;
pub use pptx::read_pptx;
pub use word_edit::edit_docx;
pub use xlsx::read_xlsx;

pub const DOCX_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
pub const XLSX_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
pub const PPTX_TYPE: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";
