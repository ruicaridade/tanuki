use std::collections::{BTreeMap, BTreeSet};

use crate::schema::access::BotAccessLevel;
use crate::schema::connection::{BotConnectionVersion, PluginName};
use crate::schema::{JsonObject, schema};
use crate::text;

text!(pub ToolName(1..=200) matching r"^[A-Za-z0-9_.-]{1,200}$");

#[schema]
#[derive(Default)]
pub enum Decision {
    Allow,
    Approval,
    #[default]
    Deny,
}

#[schema]
#[serde(untagged)]
pub enum EnforcedValue {
    Text(String),
    Flag(bool),
}

#[schema]
pub struct ArgumentRule {
    #[garde(length(min = 1))]
    pub argument: String,
    #[serde(default)]
    pub values: Option<BTreeSet<String>>,
    #[serde(default)]
    #[garde(custom(constrains(&self.values)))]
    pub prefix: Option<String>,
}

fn constrains(values: &Option<BTreeSet<String>>) -> impl FnOnce(&Option<String>, &()) -> garde::Result + '_ {
    move |prefix, ()| match (values, prefix.as_deref()) {
        (None, None) => Err(garde::Error::new("A constraint requires allowed values or a prefix")),
        (_, Some("")) => Err(garde::Error::new("A prefix can't be empty")),
        _ => Ok(()),
    }
}

impl ArgumentRule {
    pub fn accepts(&self, arguments: &JsonObject) -> bool {
        let Some(value) = arguments.get(&self.argument).and_then(|value| value.as_str()) else {
            return false;
        };

        self.values.as_ref().is_none_or(|values| values.contains(value))
            && self.prefix.as_ref().is_none_or(|prefix| value.starts_with(prefix))
    }
}

#[schema]
pub struct PermissionGroup {
    pub name: ToolName,
    #[serde(default = "unlimited")]
    pub at_most: Decision,
}

#[schema]
pub struct ToolPermission {
    pub name: ToolName,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub server: Option<String>,
    #[serde(default = "usable")]
    pub level: BotAccessLevel,
    #[serde(default = "yes")]
    pub external_write: bool,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub confirm: bool,
    #[serde(default)]
    pub enforced: BTreeMap<String, EnforcedValue>,
    #[serde(default)]
    pub arguments: Option<BTreeSet<String>>,
    #[serde(default)]
    pub default: Decision,
    #[serde(default)]
    #[garde(dive)]
    pub constraints: Vec<ArgumentRule>,
    #[serde(default)]
    #[garde(dive)]
    pub group: Option<PermissionGroup>,
}

pub(crate) fn usable() -> BotAccessLevel {
    BotAccessLevel::Use
}

fn unlimited() -> Decision {
    Decision::Allow
}

fn yes() -> bool {
    true
}

impl ToolPermission {
    pub fn new(name: &str, description: impl Into<String>) -> Self {
        Self {
            name: name.parse().unwrap_or_else(|reason| panic!("invalid tool name {name:?}: {reason}")),
            description: description.into(),
            server: None,
            level: BotAccessLevel::Use,
            external_write: true,
            read_only: false,
            confirm: false,
            enforced: BTreeMap::new(),
            arguments: None,
            default: Decision::Deny,
            constraints: Vec::new(),
            group: None,
        }
    }

    pub fn upstream(server: &str, tool: &str, description: impl Into<String>) -> Self {
        Self { server: Some(server.to_owned()), ..Self::new(&format!("{server}_{tool}"), description) }
    }

    pub fn read_only(mut self) -> Self {
        self.external_write = false;
        self.read_only = true;
        self
    }

    pub fn confirm(mut self) -> Self {
        self.confirm = true;
        self
    }

    pub fn level(mut self, level: BotAccessLevel) -> Self {
        self.level = level;
        self
    }

    pub fn default(mut self, decision: Decision) -> Self {
        self.default = decision;
        self
    }

    pub fn group(mut self, name: ToolName, at_most: Decision) -> Self {
        self.group = Some(PermissionGroup { name, at_most });
        self
    }

    pub fn arguments<'a>(mut self, names: impl IntoIterator<Item = &'a str>) -> Self {
        self.arguments = Some(names.into_iter().map(str::to_owned).collect());
        self
    }

    pub fn enforce(mut self, argument: &str, value: EnforcedValue) -> Self {
        self.enforced.insert(argument.to_owned(), value);
        self
    }
}

#[schema]
pub struct PluginGrant {
    #[serde(default)]
    pub binding: Option<BotConnectionVersion>,
    pub plugin: PluginName,
    pub tool: ToolName,
    pub decision: Decision,
    #[serde(default)]
    #[garde(dive)]
    pub constraints: Vec<ArgumentRule>,
}

#[schema]
pub struct PermissionDetail {
    #[serde(flatten)]
    pub permission: ToolPermission,
    pub plugin: String,
    pub decision: Decision,
    #[serde(default)]
    pub bot_constraints: Vec<ArgumentRule>,
}

#[schema]
pub struct PermissionUpdate {
    pub decision: Decision,
    #[serde(default)]
    #[garde(dive)]
    pub constraints: Option<Vec<ArgumentRule>>,
}

#[schema]
pub struct PermissionsPatch {
    #[garde(length(min = 1, max = 500))]
    pub decisions: BTreeMap<ToolName, Decision>,
}
