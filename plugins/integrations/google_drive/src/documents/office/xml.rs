use std::collections::HashMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use roxmltree::Node;

pub const RELATIONSHIP_ID: Name =
    ("http://schemas.openxmlformats.org/officeDocument/2006/relationships", "id");

const LABEL_LIMIT: usize = 255;

pub type Name = (&'static str, &'static str);

pub fn elements<'a, 'input>(node: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(Node::is_element)
}

pub fn child<'a, 'input>(node: Node<'a, 'input>, name: Name) -> Option<Node<'a, 'input>> {
    node.children().find(|child| child.has_tag_name(name))
}

pub fn named<'a, 'input>(node: Node<'a, 'input>, name: Name) -> impl Iterator<Item = Node<'a, 'input>> {
    node.descendants().filter(move |found| found.has_tag_name(name))
}

pub fn local_name<'a>(node: Node<'a, '_>, namespace: &str) -> Option<&'a str> {
    let name = node.tag_name();
    (name.namespace() == Some(namespace)).then(|| name.name())
}

pub fn text(node: Node) -> String {
    node.children().filter(Node::is_text).filter_map(|part| part.text()).collect()
}

pub fn joined_text(node: Node, name: Name) -> String {
    named(node, name).map(text).collect()
}

pub fn label(value: &str) -> String {
    value.chars().take(LABEL_LIMIT).collect()
}

pub fn labels(node: Node, name: Name, key: &str, value: &str) -> HashMap<String, String> {
    let labelled = named(node, name);
    labelled
        .filter_map(|found| Some((found.attribute(key)?.to_owned(), label(found.attribute(value)?))))
        .collect()
}

pub fn timestamp(value: Option<&str>) -> Option<DateTime<Utc>> {
    let value = value?;
    let zoned = DateTime::parse_from_rfc3339(value).map(|time| time.to_utc());
    let unzoned = || NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.f").map(|time| time.and_utc());

    zoned.or_else(|_| unzoned()).ok()
}
