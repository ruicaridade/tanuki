use std::collections::BTreeSet;

use indexmap::IndexMap;
use roxmltree::Node;

use crate::documents::marks::{join_changes, number};
use crate::documents::office::docx::{WORD, attribute, part, word};
use crate::documents::office::xml::elements;

const TWIPS_PER_POINT: f64 = 20.0;
const UNITS_PER_LINE: f64 = 240.0;

pub fn describe_run(before: Option<Node>, after: Node) -> String {
    describe_changes(before, after, &["rPrChange", "bCs", "iCs", "szCs", "lang", "ins", "del"])
}

pub fn describe_paragraph(before: Option<Node>, after: Node) -> String {
    describe_changes(before, after, &["rPr", "pPrChange", "sectPr"])
}

pub fn describe_section(before: Option<Node>, after: Node) -> String {
    describe_changes(before, after, &["sectPrChange", "headerReference", "footerReference"])
}

pub fn describe_grid(before: Option<Node>, after: Node) -> String {
    let (before, after) = (column_widths(before), column_widths(Some(after)));
    format!("column widths {after} (was {before})")
}

pub fn describe_table(before: Option<Node>, after: Node) -> String {
    let (before, after) = (table_style(before), table_style(Some(after)));

    if before == after {
        return "table properties".to_owned();
    }

    format!("table style {before} to {after}")
}

fn describe_changes(before: Option<Node>, after: Node, ignored: &[&str]) -> String {
    let old = properties(before, ignored);
    let new = properties(Some(after), ignored);
    let mut parts = Vec::new();

    for (name, property) in &new {
        match old.get(name) {
            Some(previous) if is_alike(*previous, *property) => {}
            Some(previous) => parts.push(format!("{} (was {})", describe(*property), describe(*previous))),
            None => parts.push(describe(*property)),
        }
    }

    let removed = old.iter().filter(|(name, _)| !new.contains_key(*name));
    parts.extend(removed.map(|(name, previous)| format!("no {} (was {})", label(name), describe(*previous))));

    join_changes(parts, "formatting")
}

fn properties<'a, 'input>(
    node: Option<Node<'a, 'input>>,
    ignored: &[&str],
) -> IndexMap<&'a str, Node<'a, 'input>> {
    let listed = node.into_iter().flat_map(elements);
    listed.map(|node| (node.tag_name().name(), node)).filter(|(name, _)| !ignored.contains(name)).collect()
}

fn is_alike(left: Node, right: Node) -> bool {
    if left.tag_name() != right.tag_name() || attributes(left) != attributes(right) {
        return false;
    }

    let (left, right): (Vec<_>, Vec<_>) = (elements(left).collect(), elements(right).collect());
    left.len() == right.len() && left.into_iter().zip(right).all(|(left, right)| is_alike(left, right))
}

fn attributes<'a>(node: Node<'a, '_>) -> BTreeSet<(Option<&'a str>, &'a str, &'a str)> {
    node.attributes().map(|attribute| (attribute.namespace(), attribute.name(), attribute.value())).collect()
}

fn describe(property: Node) -> String {
    let name = property.tag_name().name();
    let label = label(name);
    let value = attribute(property, "val");

    match (name, value) {
        (
            "b" | "i" | "strike" | "dstrike" | "caps" | "smallCaps" | "vanish" | "keepNext" | "keepLines",
            value,
        ) => match value {
            Some("0" | "false" | "off") => format!("not {label}"),
            _ => label.to_owned(),
        },
        ("sz", Some(half_points)) if let Ok(size) = half_points.parse::<u32>() => {
            format!("{label} {}pt", number(f64::from(size) / 2.0))
        }
        ("rFonts", _) => {
            let fonts = [attribute(property, "ascii"), attribute(property, "hAnsi")];
            let font = fonts.into_iter().flatten().find(|font| !font.is_empty());
            format!("{label} {}", font.unwrap_or("changed"))
        }
        (_, Some(value)) => format!("{label} {value}"),
        (_, None) => describe_measures(label, property),
    }
}

fn describe_measures(label: &str, property: Node) -> String {
    let in_lines = matches!(attribute(property, "lineRule"), None | Some("auto"));
    let measures: Vec<String> = property
        .attributes()
        .map(|attribute| {
            let (name, value) = (attribute.name(), attribute.value());

            match value.parse::<i32>() {
                Ok(units) if name == "line" && in_lines => {
                    format!("{name} {} lines", number(f64::from(units) / UNITS_PER_LINE))
                }
                Ok(twips) => format!("{name} {}", points(twips)),
                Err(_) => format!("{name} {value}"),
            }
        })
        .collect();

    format!("{label} {}", join_changes(measures, "changed"))
}

fn points(twips: i32) -> String {
    format!("{}pt", number(f64::from(twips) / TWIPS_PER_POINT))
}

fn column_widths(grid: Option<Node>) -> String {
    let columns = grid.into_iter().flat_map(elements).filter(|column| word(*column) == Some("gridCol"));
    let widths = columns.map(|column| {
        let width = attribute(column, "w").unwrap_or_default();
        width.parse().map_or_else(|_| width.to_owned(), points)
    });
    join_changes(widths.collect(), "none")
}

fn table_style<'a>(properties: Option<Node<'a, '_>>) -> &'a str {
    properties
        .and_then(|properties| part(properties, "tblStyle"))
        .and_then(|style| style.attribute((WORD, "val")))
        .unwrap_or("none")
}

fn label(name: &str) -> &str {
    match name {
        "b" => "bold",
        "i" => "italic",
        "strike" => "struck through",
        "dstrike" => "double struck through",
        "caps" => "all caps",
        "smallCaps" => "small caps",
        "vanish" => "hidden",
        "u" => "underline",
        "color" => "colour",
        "rFonts" => "font",
        "sz" => "size",
        "vertAlign" => "position",
        "rStyle" => "character style",
        "pStyle" => "style",
        "jc" => "alignment",
        "ind" => "indent",
        "numPr" => "list numbering",
        "keepNext" => "keep with next",
        "keepLines" => "keep lines together",
        "pageBreakBefore" => "page break before",
        "shd" => "shading",
        "pBdr" => "borders",
        "tabs" => "tab stops",
        "outlineLvl" => "outline level",
        "pgSz" => "page size",
        "pgMar" => "margins",
        "cols" => "columns",
        "type" => "section start",
        "pgNumType" => "page numbering",
        "titlePg" => "different first page",
        name => name,
    }
}
