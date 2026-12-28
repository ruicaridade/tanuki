use jsonschema::Validator;
use serde_json::Value;
use tanuki::Result;
use tanuki::schema::{Invalid, JsonObject, Problem};

pub struct Fields {
    schema: Value,
    validator: Validator,
}

impl Fields {
    pub fn new(schema: &Value) -> Result<Self, String> {
        if schema["type"] != "object" {
            return Err("a schema describes an object, with \"type\": \"object\"".to_owned());
        }

        let validator = jsonschema::validator_for(schema).map_err(|error| error.to_string())?;
        Ok(Self { schema: schema.clone(), validator })
    }

    pub fn has(&self, field: &str) -> bool {
        self.schema["properties"].get(field).is_some()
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
