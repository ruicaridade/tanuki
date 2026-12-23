use tanuki::prelude::*;
use tanuki::schema::text::text;

text!(pub WordPath(1..=500) matching r"(?i)\.docx$");

#[schema]
pub struct WordReplacement {
    #[garde(length(chars, min = 1, max = 4000))]
    pub find: String,
    #[garde(length(chars, max = 10000))]
    pub replace: String,
    #[serde(default = "once")]
    #[garde(range(min = 1, max = 100))]
    pub occurrences: usize,
}

fn once() -> usize {
    1
}

#[schema]
pub struct WordEdit {
    pub path: WordPath,
    #[garde(length(min = 1, max = 100), dive)]
    pub replacements: Vec<WordReplacement>,
    #[serde(default = "tracked")]
    pub tracked: bool,
}

fn tracked() -> bool {
    true
}

#[schema]
pub struct WordEditDetail {
    pub path: String,
    pub replacements: usize,
    pub tracked: bool,
}
