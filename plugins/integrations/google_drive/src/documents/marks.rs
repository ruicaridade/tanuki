use quick_xml::escape::escape;

pub const EMPTY_CELL: &str = "(empty cell)";

pub fn tag<'a>(
    name: &str,
    attributes: impl IntoIterator<Item = (&'static str, Option<&'a str>)>,
    inner: &str,
) -> String {
    let attributes: String = attributes
        .into_iter()
        .filter_map(|(key, value)| Some((key, value.filter(|value| !value.is_empty())?)))
        .map(|(key, value)| format!(" {key}=\"{}\"", escape(value)))
        .collect();

    format!("<{name}{attributes}>{inner}</{name}>")
}

pub fn join_changes(parts: Vec<String>, otherwise: &str) -> String {
    let changes = parts.join(", ");
    if changes.is_empty() { otherwise.to_owned() } else { changes }
}

pub fn number(value: f64) -> String {
    let rounded: f64 = format!("{value:.5e}").parse().unwrap_or(value);
    rounded.to_string()
}

pub fn join_filled(lines: impl IntoIterator<Item = String>, separator: &str) -> String {
    let filled: Vec<String> = lines.into_iter().filter(|line| !line.trim().is_empty()).collect();
    filled.join(separator)
}
