use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;
use tanuki::schema::JsonObject;

use crate::catalog::{AppSlug, CatalogTool, ToolKind, ToolSlug};

#[derive(Deserialize)]
pub struct RpcAnswer {
    #[serde(default)]
    pub id: Value,
    pub result: Option<Value>,
    pub error: Option<RpcError>,
}

#[derive(Deserialize)]
pub struct RpcError {
    pub code: i64,
    #[serde(default)]
    pub message: String,
}

#[derive(Deserialize)]
pub struct CallAnswer {
    #[serde(default)]
    pub content: Vec<CallContent>,
    #[serde(default, rename = "isError")]
    pub is_error: bool,
}

#[derive(Deserialize)]
pub struct CallContent {
    #[serde(default)]
    pub text: String,
}

#[derive(Deserialize)]
pub struct Envelope {
    pub successful: bool,
    #[serde(default)]
    pub data: Value,
    #[serde(default)]
    pub error: Option<Value>,
}

#[derive(Deserialize)]
pub struct MetaTools {
    pub tools: Vec<MetaTool>,
}

#[derive(Deserialize)]
pub struct MetaTool {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Deserialize)]
pub struct Schemas {
    #[serde(default)]
    pub tool_schemas: BTreeMap<String, ToolSchema>,
}

#[derive(Deserialize)]
pub struct Search {
    #[serde(default)]
    pub results: Vec<SearchResult>,
    #[serde(default)]
    pub tool_schemas: BTreeMap<String, ToolSchema>,
}

#[derive(Deserialize)]
pub struct SearchResult {
    #[serde(default)]
    pub primary_tool_slugs: Vec<String>,
    #[serde(default)]
    pub related_tool_slugs: Vec<String>,
}

#[derive(Deserialize)]
pub struct ToolSchema {
    pub toolkit: String,
    pub tool_slug: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub input_schema: JsonObject,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    annotations: JsonObject,
}

impl ToolSchema {
    pub fn catalogued(&self) -> Option<CatalogTool> {
        let app: AppSlug = self.toolkit.parse().ok()?;
        let slug: ToolSlug = self.tool_slug.parse().ok()?;
        let annotated = self.annotations.iter().filter(|(_, value)| **value == Value::Bool(true));
        let hints = annotated.map(|(hint, _)| hint.as_str()).chain(self.tags.iter().map(String::as_str));

        Some(CatalogTool { app, slug, kind: ToolKind::marked(&hints.collect()) })
    }
}

#[derive(Deserialize)]
pub struct Connections {
    #[serde(default)]
    pub results: BTreeMap<String, AppConnections>,
}

#[derive(Default, Deserialize)]
pub struct AppConnections {
    pub redirect_url: Option<String>,
    #[serde(default)]
    pub accounts: Vec<Account>,
}

#[derive(Clone, Deserialize)]
pub struct Account {
    pub id: String,
    pub alias: Option<String>,
    #[serde(default)]
    pub status: String,
}

impl Account {
    pub fn unchecked(id: String) -> Self {
        Self { id, alias: None, status: String::new() }
    }

    pub fn is_active(&self) -> bool {
        self.status.eq_ignore_ascii_case("active")
    }

    pub fn is_named(&self, name: &str) -> bool {
        self.id == name || self.alias.as_deref() == Some(name)
    }

    pub fn label(&self) -> String {
        match &self.alias {
            Some(alias) => format!("{} ({alias})", self.id),
            None => self.id.clone(),
        }
    }
}

#[derive(Default, Deserialize)]
pub struct Executions {
    #[serde(default)]
    pub results: Vec<Execution>,
    pub remote_file_info: Option<Value>,
}

#[derive(Deserialize)]
pub struct Execution {
    pub tool_slug: String,
    #[serde(default)]
    pub response: Value,
    pub error: Option<Value>,
}
