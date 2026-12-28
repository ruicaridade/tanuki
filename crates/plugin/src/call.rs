use garde::Validate;
use rmcp::model::{JsonObject, Tool};
use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, SchemaGenerator};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tanuki_protocol::{PluginContext, PluginEvent};

use crate::refusal::{Refusal, Result};

pub struct ToolCall {
    pub name: String,
    pub arguments: JsonObject,
    pub context: PluginContext,
}

impl ToolCall {
    pub fn read<T: DeserializeOwned + Validate<Context = ()>>(&self) -> Result<T> {
        parse(Value::Object(self.arguments.clone()))
    }
}

pub struct ToolImage {
    pub data_base64: String,
    pub media_type: String,
}

pub struct ToolAnswer {
    pub result: Value,
    pub image: Option<ToolImage>,
    pub events: Vec<PluginEvent>,
}

impl ToolAnswer {
    pub fn new(result: &impl Serialize) -> Result<Self> {
        let result = serde_json::to_value(result).map_err(Refusal::permanent)?;
        Ok(Self { result, image: None, events: Vec::new() })
    }

    pub fn image(image: ToolImage) -> Self {
        Self { result: Value::Null, image: Some(image), events: Vec::new() }
    }

    pub fn event(mut self, event_type: &str, data: Value) -> Self {
        let data = data.as_object().cloned().unwrap_or_default();
        self.events.push(PluginEvent { event_type: event_type.to_owned(), data, ..PluginEvent::default() });
        self
    }
}

pub fn parse<T: DeserializeOwned + Validate<Context = ()>>(value: Value) -> Result<T> {
    let parsed: T = serde_path_to_error::deserialize(value).map_err(Refusal::refused)?;
    parsed.validate().map_err(|report| Refusal::refused(report.to_string().trim()))?;
    Ok(parsed)
}

pub fn tool<T: JsonSchema>(name: &'static str, description: &'static str) -> Tool {
    let settings = SchemaSettings::draft2020_12().with(|settings| settings.meta_schema = None);
    let schema = SchemaGenerator::new(settings).into_root_schema_for::<T>().to_value();
    Tool::new(name, description, schema.as_object().cloned().unwrap_or_default())
}
