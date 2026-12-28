use std::mem;

use schemars::generate::SchemaSettings;
use schemars::transform::RecursiveTransform;
use schemars::{JsonSchema, Schema};
use serde_json::{Map, Value, json};

const LEFT_OUT: [&str; 3] = ["title", "default", "format"];

pub fn parameters<Arguments: JsonSchema>() -> Value {
    let mut settings = SchemaSettings::draft2020_12().with_transform(RecursiveTransform(simplify));
    settings.inline_subschemas = true;
    settings.meta_schema = None;

    let mut schema = settings.into_generator().into_root_schema_for::<Arguments>();
    schema.remove("description");
    schema.to_value()
}

fn simplify(schema: &mut Schema) {
    let Some(schema) = schema.as_object_mut() else {
        return;
    };
    schema.retain(|name, _| !LEFT_OUT.contains(&name.as_str()));

    let required = schema.get("required").and_then(Value::as_array).cloned().unwrap_or_default();
    let Some(Value::Object(properties)) = schema.get_mut("properties") else {
        return;
    };
    for (name, property) in properties {
        if let Value::Object(property) = property
            && !required.iter().any(|required| required == name)
        {
            omit_null(property);
        }
    }
    schema.entry("additionalProperties").or_insert(false.into());
}

fn omit_null(property: &mut Map<String, Value>) {
    if let Some(Value::Array(choices)) = property.get_mut("anyOf") {
        choices.retain(|choice| *choice != json!({"type": "null"}));

        if let [Value::Object(only)] = choices.as_mut_slice() {
            let only = mem::take(only);
            property.remove("anyOf");
            for (name, value) in only {
                property.entry(name).or_insert(value);
            }
        }
    }

    if let Some(Value::Array(types)) = property.get_mut("type") {
        types.retain(|kind| kind != "null");

        if let [only] = types.as_slice() {
            let only = only.clone();
            property.insert("type".to_owned(), only);
        }
        if let Some(Value::Array(values)) = property.get_mut("enum") {
            values.retain(|value| !value.is_null());
        }
    }
}
