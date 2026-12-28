use jsonschema::Validator;
use serde_json::Value;
use tanuki::Result;
use tanuki::schema::{Invalid, JsonObject, Problem};

const REFERENCE: &str = "$ref";
const DEFINITIONS: [&str; 2] = ["$defs", "definitions"];

pub struct Fields {
    pub schema: Value,
    validator: Validator,
}

impl Fields {
    pub fn new(schema: &Value) -> Result<Self, String> {
        let given = schema;
        let schema = inline(given)?;

        if schema["type"] != "object" {
            return Err("a schema describes an object, with \"type\": \"object\"".to_owned());
        }

        let validator = jsonschema::validator_for(given).map_err(|error| error.to_string())?;
        Ok(Self { schema, validator })
    }

    pub fn has(&self, field: &str) -> bool {
        self.schema["properties"].get(field).is_some()
    }

    pub fn describes(&self, path: &str) -> bool {
        let mut place = Some(&self.schema);

        for name in path.split('.') {
            let Some(schema) = place else { return true };
            let options = alternatives(schema);

            if let Some(property) = options.iter().find_map(|option| option["properties"].get(name)) {
                place = Some(property);
            } else if options.iter().any(|option| is_open(option)) {
                place = None;
            } else {
                return false;
            }
        }

        true
    }

    pub fn complete(&self, given: &JsonObject) -> Result<JsonObject> {
        let mut fields = given.clone();

        for (name, property) in self.schema["properties"].as_object().into_iter().flatten() {
            if let Some(default) = property.get("default").filter(|_| !fields.contains_key(name)) {
                fields.insert(name.clone(), default.clone());
            }
        }

        self.check(&fields)?;
        Ok(fields)
    }

    pub fn check(&self, fields: &JsonObject) -> Result {
        let fields = Value::Object(fields.clone());
        let problems: Vec<_> = self
            .validator
            .iter_errors(&fields)
            .map(|error| Problem {
                loc: error
                    .instance_path()
                    .to_string()
                    .split('/')
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned)
                    .collect(),
                msg: error.masked().to_string(),
                kind: "value_error".to_owned(),
            })
            .collect();

        if problems.is_empty() { Ok(()) } else { Err(Invalid { problems }.into()) }
    }
}

fn inline(schema: &Value) -> Result<Value, String> {
    let mut inlined = expand(schema, schema, &mut Vec::new())?;

    if let Some(schema) = inlined.as_object_mut() {
        schema.retain(|name, _| !DEFINITIONS.contains(&name.as_str()));
    }

    Ok(inlined)
}

fn expand(root: &Value, schema: &Value, within: &mut Vec<String>) -> Result<Value, String> {
    let fields = match schema {
        Value::Array(items) => {
            return items.iter().map(|item| expand(root, item, within)).collect();
        }
        Value::Object(fields) => fields,
        plain => return Ok(plain.clone()),
    };
    let is_root = std::ptr::eq(root, schema);
    let mut expanded = JsonObject::new();

    if let Some(reference) = fields.get(REFERENCE).and_then(Value::as_str) {
        let place = reference.strip_prefix('#').ok_or_else(|| format!("{reference:?} leaves the schema"))?;
        let target = root.pointer(place).ok_or_else(|| format!("the schema has no {reference:?}"))?;

        if within.iter().any(|known| known == reference) {
            return Ok(Value::Bool(true));
        }

        within.push(reference.to_owned());
        let target = expand(root, target, within)?;
        within.pop();

        match target {
            Value::Object(target) => expanded = target,
            whole => return Ok(whole),
        }
    }

    for (name, field) in fields {
        let is_definitions = is_root && DEFINITIONS.contains(&name.as_str());

        if !is_definitions && !(name == REFERENCE && field.is_string()) {
            expanded.insert(name.clone(), expand(root, field, within)?);
        }
    }

    Ok(expanded.into())
}

fn alternatives(schema: &Value) -> Vec<&Value> {
    let nested = ["anyOf", "oneOf", "allOf"].iter().filter_map(|name| schema[*name].as_array()).flatten();
    [schema].into_iter().chain(nested.flat_map(alternatives)).collect()
}

fn is_open(schema: &Value) -> bool {
    match schema {
        Value::Bool(open) => *open,
        Value::Object(schema) => {
            let closing = ["properties", "anyOf", "oneOf", "allOf"];
            schema.get("type").is_none_or(|kind| kind == "object")
                && !closing.iter().any(|name| schema.contains_key(*name))
                && schema.get("additionalProperties") != Some(&Value::Bool(false))
        }
        _ => false,
    }
}
