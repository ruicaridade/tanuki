use roxmltree::Node;

use crate::documents::marks::tag;
use crate::documents::office::docx::{attribute, word};

pub fn revision(node: Node) -> Option<&'static str> {
    match word(node)? {
        "ins" | "moveTo" => Some("ins"),
        "del" | "moveFrom" => Some("del"),
        _ => None,
    }
}

pub fn mark(kind: &str, revision: Node, inner: &str) -> String {
    write_mark(kind, revision, inner, None)
}

pub fn mark_format(revision: Node, inner: &str, change: &str) -> String {
    write_mark("format", revision, inner, Some(change))
}

pub fn mark_row<'a, 'input: 'a>(marks: impl Iterator<Item = Node<'a, 'input>>, text: String) -> String {
    marks.fold(text, |text, node| match (revision(node), word(node)) {
        (Some(kind), _) => mark(kind, node, &text),
        (None, Some("trPrChange")) => mark_format(node, &text, "row properties"),
        _ => text,
    })
}

pub fn mark_cell<'a, 'input: 'a>(marks: impl Iterator<Item = Node<'a, 'input>>, text: String) -> String {
    marks.fold(text, |text, node| match word(node) {
        Some("cellIns") => mark("ins", node, &text),
        Some("cellDel") => mark("del", node, &text),
        Some("cellMerge") => mark_format(node, &text, "cell merge"),
        Some("tcPrChange") => mark_format(node, &text, "cell properties"),
        _ => text,
    })
}

pub fn changes_cell(node: Node) -> bool {
    matches!(word(node), Some("cellIns" | "cellDel" | "cellMerge" | "tcPrChange"))
}

fn write_mark(kind: &str, revision: Node, inner: &str, change: Option<&str>) -> String {
    if inner.is_empty() {
        return String::new();
    }

    let moved = matches!(word(revision), Some("moveTo" | "moveFrom")).then_some("true");
    let attributes = [
        ("author", attribute(revision, "author")),
        ("date", attribute(revision, "date")),
        ("change", change),
        ("moved", moved),
    ];
    tag(kind, attributes, inner)
}
