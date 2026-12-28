use garde::Validate;
use schemars::JsonSchema;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use serde_with::rust::double_option;
use tanuki_plugin::protocol::{PluginConnection, PluginContext};
use tanuki_plugin::{Refusal, Result, parse};
use uuid::Uuid;

const TEAM: &str = "A Linear team key, as ENG";
const ISSUE: &str = "The issue's identifier, as ENG-123";

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct LinearCredential {
    pub client_secret: SecretString,
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct LinearSettings {
    #[garde(length(min = 1))]
    pub client_id: String,
    #[serde(default = "yes")]
    pub read_only: bool,
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct LinearBotSettings {
    #[serde(default)]
    pub teams: Option<Vec<String>>,
}

pub struct Assignment {
    pub connection_id: Uuid,
    pub connection: String,
    pub client_secret: SecretString,
    pub settings: LinearSettings,
    pub bot_settings: LinearBotSettings,
    bot: String,
    bots: Vec<String>,
    sharing_app: Vec<String>,
}

impl Assignment {
    pub fn read(context: &PluginContext) -> Result<Self> {
        let held = held(context)?;
        let credential: LinearCredential = parse(Value::Object(held.credential.clone()))?;
        Self::of(context, held, credential.client_secret)
    }

    pub fn planned(context: &PluginContext) -> Result<Self> {
        Self::of(context, held(context)?, SecretString::default())
    }

    fn of(context: &PluginContext, held: &PluginConnection, client_secret: SecretString) -> Result<Self> {
        let settings: LinearSettings = parse(Value::Object(held.settings.clone()))?;
        let bot_settings: LinearBotSettings = parse(Value::Object(held.bot_settings.clone()))?;
        let sharing = held.others.iter().filter(|other| other.settings["client_id"] == *settings.client_id);

        Ok(Self {
            connection_id: held.id,
            connection: held.name.clone(),
            client_secret,
            sharing_app: sharing.map(|other| other.name.clone()).collect(),
            settings,
            bot_settings,
            bot: context.bot.name.clone(),
            bots: held.bots.clone(),
        })
    }

    pub fn sharing_app(&self) -> Option<&str> {
        self.sharing_app.first().map(String::as_str)
    }

    pub fn shared_with(&self) -> Vec<&str> {
        let others = self.bots.iter().filter(|name| !self.settings.read_only && **name != self.bot);
        others.map(String::as_str).collect()
    }

    pub fn writable(&self) -> bool {
        !self.settings.read_only && self.sharing_app.is_empty() && self.bots == [self.bot.as_str()]
    }

    pub fn allows(&self, team: &str) -> bool {
        let teams = self.bot_settings.teams.as_ref();
        teams.is_none_or(|teams| teams.iter().any(|allowed| allowed.eq_ignore_ascii_case(team)))
    }
}

fn held(context: &PluginContext) -> Result<&PluginConnection> {
    context.connection.as_ref().ok_or_else(|| Refusal::refused("Linear needs a connection"))
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    None,
    Urgent,
    High,
    Medium,
    Low,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct IssueCreate {
    #[garde(length(chars, min = 1, max = 10), pattern("^[A-Za-z0-9_]+$"))]
    #[schemars(description = TEAM)]
    pub team: String,
    #[garde(length(chars, min = 1, max = 255))]
    pub title: String,
    #[garde(length(chars, max = 100_000))]
    #[schemars(description = "Markdown")]
    pub description: Option<String>,
    pub priority: Option<Priority>,
    #[garde(length(chars, min = 3, max = 320))]
    pub assignee_email: Option<String>,
    #[garde(length(chars, min = 1, max = 80))]
    #[schemars(description = "Workflow state name, as Todo")]
    pub state: Option<String>,
    #[serde(default)]
    #[garde(length(max = 20), inner(length(chars, min = 1, max = 161)))]
    #[schemars(description = "Label names; write Group/Label for a label in a group whose name \
        another label shares")]
    pub labels: Vec<String>,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct IssuePatch {
    #[garde(length(chars, min = 1, max = 64))]
    #[schemars(description = ISSUE)]
    pub issue: String,
    #[garde(length(chars, min = 1, max = 255))]
    pub title: Option<String>,
    #[garde(length(chars, max = 100_000))]
    #[schemars(description = "Markdown; replaces the description")]
    pub description: Option<String>,
    pub priority: Option<Priority>,
    #[serde(default, deserialize_with = "double_option::deserialize")]
    #[garde(inner(length(chars, min = 3, max = 320)))]
    #[schemars(description = "Pass null to unassign the issue")]
    pub assignee_email: Option<Option<String>>,
    #[garde(length(chars, min = 1, max = 80))]
    #[schemars(description = "Workflow state name, as Done")]
    pub state: Option<String>,
    #[garde(inner(length(max = 20), inner(length(chars, min = 1, max = 161))))]
    #[schemars(description = "Label names; write Group/Label for a label in a group whose name \
        another label shares; replaces every label")]
    pub labels: Option<Vec<String>>,
}

impl IssuePatch {
    pub fn changed(&self) -> Vec<&'static str> {
        let fields = [
            ("assignee_email", self.assignee_email.is_some()),
            ("description", self.description.is_some()),
            ("labels", self.labels.is_some()),
            ("priority", self.priority.is_some()),
            ("state", self.state.is_some()),
            ("title", self.title.is_some()),
        ];

        fields.into_iter().filter(|(_, changed)| *changed).map(|(name, _)| name).collect()
    }
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct CommentCreate {
    #[garde(length(chars, min = 1, max = 64))]
    #[schemars(description = ISSUE)]
    pub issue: String,
    #[garde(length(chars, min = 1, max = 100_000))]
    #[schemars(description = "Markdown")]
    pub body: String,
}

#[derive(Serialize)]
pub struct IssueDetail {
    pub id: String,
    pub identifier: String,
    pub title: String,
    pub url: String,
    pub team: String,
}

impl IssueDetail {
    pub fn event(&self) -> Value {
        json!({ "issue_id": self.id, "identifier": self.identifier, "team": self.team, "url": self.url })
    }
}

#[derive(Serialize)]
pub struct CommentDetail {
    pub id: String,
    pub url: String,
    pub issue: String,
}

fn yes() -> bool {
    true
}
