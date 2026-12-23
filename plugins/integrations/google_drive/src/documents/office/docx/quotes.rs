use std::collections::HashMap;

const QUOTE_LIMIT: usize = 4000;

#[derive(Default)]
pub struct Quotes {
    text: String,
    spans: HashMap<String, Span>,
}

struct Span {
    start: usize,
    end: Option<usize>,
}

impl Quotes {
    pub fn open(&mut self, comment: &str) {
        self.spans.entry(comment.to_owned()).or_insert(Span { start: self.text.len(), end: None });
    }

    pub fn close(&mut self, comment: &str) {
        if let Some(span) = self.spans.get_mut(comment) {
            span.end = Some(self.text.len());
        }
    }

    pub fn push(&mut self, text: &str) {
        self.text.push_str(text);
    }

    pub fn get(&self, comment: &str) -> Option<String> {
        let span = self.spans.get(comment)?;
        let quoted = &self.text[span.start..span.end.unwrap_or(self.text.len())];
        let quoted: String = quoted.chars().take(QUOTE_LIMIT).collect();

        Some(quoted.trim().to_owned()).filter(|quoted| !quoted.is_empty())
    }
}
