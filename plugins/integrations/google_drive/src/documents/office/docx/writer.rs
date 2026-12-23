use std::mem::take;

use quick_xml::escape::escape;
use roxmltree::Node;

use crate::documents::marks::{EMPTY_CELL, join_filled};
use crate::documents::office::docx::changes::{
    changes_cell, mark, mark_cell, mark_format, mark_row, revision,
};
use crate::documents::office::docx::properties::{
    describe_grid, describe_paragraph, describe_run, describe_section, describe_table,
};
use crate::documents::office::docx::quotes::Quotes;
use crate::documents::office::docx::{attribute, part, word};
use crate::documents::office::xml::{self, elements, local_name};

const COMPATIBILITY: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const SECTION: &str = "(section layout)";
const PARAGRAPH: &str = "¶";

#[derive(Default)]
pub struct DocxWriter {
    pub quotes: Quotes,
}

impl DocxWriter {
    pub fn text(&mut self, parent: Node) -> String {
        join_filled(self.blocks(parent), "\n").trim().to_owned()
    }

    fn blocks(&mut self, parent: Node) -> Vec<String> {
        let mut lines = Vec::new();

        for node in elements(parent) {
            match word(node) {
                Some("p") => lines.push(self.paragraph(node)),
                Some("tbl") => lines.push(self.table(node)),
                Some("sdt") => {
                    lines.extend(part(node, "sdtContent").into_iter().flat_map(|it| self.blocks(it)))
                }
                Some("customXml") => lines.extend(self.blocks(node)),
                Some("sectPr") => lines.push(section(node)),
                _ => lines.push(self.inline(node)),
            }
        }

        lines
    }

    fn paragraph(&mut self, paragraph: Node) -> String {
        let children = elements(paragraph).filter(|child| word(*child) != Some("pPr"));
        let text: String = children.map(|child| self.inline(child)).collect();

        let Some(properties) = part(paragraph, "pPr") else {
            return text;
        };

        let text = mark_paragraph(properties, text);
        let style = part(properties, "pStyle").and_then(|style| attribute(style, "val"));

        if let Some(level) = style.and_then(heading_level)
            && !text.trim().is_empty()
        {
            return format!("{} {text}", "#".repeat(level));
        }

        match part(properties, "numPr") {
            Some(numbering) => format!("{}- {text}", "  ".repeat(list_level(numbering))),
            None => text,
        }
    }

    fn table(&mut self, table: Node) -> String {
        let rows: Vec<String> = wrapped(table, "tr").into_iter().map(|row| self.row(row)).collect();
        let mut text = rows.join("\n");

        if let Some(grid) = part(table, "tblGrid")
            && let Some(change) = part(grid, "tblGridChange")
        {
            text = mark_format(change, &text, &describe_grid(part(change, "tblGrid"), grid));
        }

        if let Some(properties) = part(table, "tblPr")
            && let Some(change) = part(properties, "tblPrChange")
        {
            text = mark_format(change, &text, &describe_table(part(change, "tblPr"), properties));
        }

        text
    }

    fn row(&mut self, row: Node) -> String {
        let cells: Vec<String> = wrapped(row, "tc").into_iter().map(|cell| self.cell(cell)).collect();
        let marks = part(row, "trPr").into_iter().flat_map(elements);

        mark_row(marks, format!("| {} |", cells.join(" | ")))
    }

    fn cell(&mut self, cell: Node) -> String {
        let text = join_filled(self.blocks(cell), " ").replace('\n', " ");
        let marks = || part(cell, "tcPr").into_iter().flat_map(elements);

        if text.is_empty() && marks().any(changes_cell) {
            return mark_cell(marks(), EMPTY_CELL.to_owned());
        }

        mark_cell(marks(), text)
    }

    fn inline(&mut self, node: Node) -> String {
        if let Some(kind) = revision(node) {
            return self.revised(kind, node);
        }

        match word(node) {
            Some("r") => self.run(node),
            Some("commentRangeStart" | "commentRangeEnd") => self.comment_marker(node),
            Some("hyperlink" | "smartTag" | "fldSimple" | "customXml") => self.inlines(node),
            Some("sdt") => part(node, "sdtContent").map(|content| self.inlines(content)).unwrap_or_default(),
            _ => String::new(),
        }
    }

    fn inlines(&mut self, parent: Node) -> String {
        elements(parent).map(|child| self.inline(child)).collect()
    }

    fn revised(&mut self, kind: &str, node: Node) -> String {
        let mut text = String::new();
        let mut inner = String::new();

        for child in elements(node) {
            if is_comment_marker(child) {
                text.push_str(&mark(kind, node, &take(&mut inner)));
                text.push_str(&self.comment_marker(child));
            } else {
                inner.push_str(&self.inline(child));
            }
        }

        text + &mark(kind, node, &inner)
    }

    fn comment_marker(&mut self, node: Node) -> String {
        let id = attribute(node, "id").unwrap_or_default();

        if word(node) == Some("commentRangeStart") {
            self.quotes.open(id);
            return format!("<comment id=\"file-{}\">", escape(id));
        }

        self.quotes.close(id);
        "</comment>".to_owned()
    }

    fn run(&mut self, run: Node) -> String {
        let mut text = String::new();

        for child in elements(run) {
            let id = attribute(child, "id").unwrap_or_default();
            let written = match word(child) {
                Some("t" | "delText") => xml::text(child),
                Some("tab") => "\t".to_owned(),
                Some("br" | "cr") => "\n".to_owned(),
                Some("noBreakHyphen") => "-".to_owned(),
                Some("footnoteReference") => format!("[^{id}]"),
                Some("endnoteReference") => format!("[^e{id}]"),
                _ => {
                    text.push_str(&self.text_boxes(child));
                    continue;
                }
            };

            self.quotes.push(&written);
            text.push_str(&written);
        }

        if let Some(properties) = part(run, "rPr")
            && let Some(change) = part(properties, "rPrChange")
        {
            return mark_format(change, &text, &describe_run(part(change, "rPr"), properties));
        }

        text
    }

    fn text_boxes(&mut self, node: Node) -> String {
        let boxes = match (word(node), local_name(node, COMPATIBILITY)) {
            (Some("drawing" | "pict"), _) => outermost_boxes(node),
            (_, Some("AlternateContent")) => {
                let branches =
                    |name| elements(node).filter(move |it| local_name(*it, COMPATIBILITY) == Some(name));
                let mut boxes = branches("Choice").chain(branches("Fallback")).map(outermost_boxes);
                boxes.find(|boxes| !boxes.is_empty()).unwrap_or_default()
            }
            _ => Vec::new(),
        };

        boxes.into_iter().map(|found| format!("\n<textbox>\n{}\n</textbox>\n", self.text(found))).collect()
    }
}

fn mark_paragraph(properties: Node, mut text: String) -> String {
    if let Some(change) = part(properties, "pPrChange") {
        text = mark_format(change, &text, &describe_paragraph(part(change, "pPr"), properties));
    }

    if let Some(properties) = part(properties, "sectPr") {
        text.push_str(&section(properties));
    }

    for node in part(properties, "rPr").into_iter().flat_map(elements) {
        if let Some(kind) = revision(node) {
            text.push_str(&mark(kind, node, PARAGRAPH));
        }
    }

    text
}

fn section(properties: Node) -> String {
    match part(properties, "sectPrChange") {
        Some(change) => mark_format(change, SECTION, &describe_section(part(change, "sectPr"), properties)),
        None => String::new(),
    }
}

fn heading_level(style: &str) -> Option<usize> {
    if style == "Title" {
        return Some(1);
    }

    let level = style.to_ascii_lowercase().strip_prefix("heading")?.trim_start().parse().ok()?;
    (1..=9).contains(&level).then_some(level)
}

fn list_level(numbering: Node) -> usize {
    let level = part(numbering, "ilvl").and_then(|level| attribute(level, "val")?.parse().ok());
    level.unwrap_or(0).min(8)
}

fn is_comment_marker(node: Node) -> bool {
    matches!(word(node), Some("commentRangeStart" | "commentRangeEnd"))
}

fn wrapped<'a, 'input>(parent: Node<'a, 'input>, name: &str) -> Vec<Node<'a, 'input>> {
    let mut found = Vec::new();

    for node in elements(parent) {
        match word(node) {
            Some(it) if it == name => found.push(node),
            Some("sdt") => {
                found.extend(part(node, "sdtContent").into_iter().flat_map(|it| wrapped(it, name)))
            }
            Some("customXml") => found.extend(wrapped(node, name)),
            _ => {}
        }
    }

    found
}

fn outermost_boxes<'a, 'input>(node: Node<'a, 'input>) -> Vec<Node<'a, 'input>> {
    let mut found = Vec::new();

    for child in elements(node) {
        match word(child) {
            Some("txbxContent") => found.push(child),
            _ => found.extend(outermost_boxes(child)),
        }
    }

    found
}
