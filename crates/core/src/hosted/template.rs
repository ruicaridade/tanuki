use serde_json::Value;
use tanuki::schema::JsonObject;

enum Part {
    Text(String),
    Field(String),
}

pub struct Template(Vec<Part>);

impl Template {
    pub fn parse(text: &str) -> Result<Self, String> {
        let unreadable = || format!("the template {text:?} needs its fields as {{field}}");
        let mut parts = Vec::new();
        let mut rest = text;

        while let Some((before, after)) = rest.split_once('{') {
            let (field, after) = after.split_once('}').ok_or_else(unreadable)?;

            if before.contains('}') || field.is_empty() || field.contains('{') {
                return Err(unreadable());
            }

            parts.push(Part::Text(before.to_owned()));
            parts.push(Part::Field(field.to_owned()));
            rest = after;
        }

        if rest.contains('}') {
            return Err(unreadable());
        }

        parts.push(Part::Text(rest.to_owned()));
        Ok(Self(parts))
    }

    pub fn fields(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|part| match part {
            Part::Field(field) => Some(field.as_str()),
            Part::Text(_) => None,
        })
    }

    pub fn begins_with(&self, start: &str) -> bool {
        matches!(self.0.first(), Some(Part::Text(text)) if text.starts_with(start))
    }

    pub fn fill(&self, payload: &JsonObject) -> String {
        let filled = self.0.iter().map(|part| match part {
            Part::Text(text) => text.clone(),
            Part::Field(field) => read_text(payload, field),
        });
        filled.collect()
    }

    pub fn fits(&self, payload: &JsonObject) -> bool {
        self.fields().all(|field| !read_text(payload, field).is_empty())
    }
}

pub fn find<'a>(payload: &'a JsonObject, path: &str) -> Option<&'a Value> {
    let mut names = path.split('.');
    let first = payload.get(names.next()?)?;
    names.try_fold(first, |value, name| value.get(name))
}

fn read_text(payload: &JsonObject, path: &str) -> String {
    match find(payload, path) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(value) => value.to_string(),
    }
}
