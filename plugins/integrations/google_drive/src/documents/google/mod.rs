mod changes;
mod document;
mod presentation;
mod spreadsheet;

pub use document::read_document;
pub use presentation::read_presentation;
pub use spreadsheet::read_spreadsheet;
