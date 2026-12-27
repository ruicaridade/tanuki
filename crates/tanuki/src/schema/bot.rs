use chrono::{DateTime, Utc};
use serde_with::rust::double_option;
use uuid::Uuid;

use crate::protocol::{IsolationPolicy, ThinkingLevel};
use crate::schema::avatar::BotAvatar;
use crate::schema::model::ModelId;
use crate::schema::schema;
use crate::schema::template::BotTemplateName;
use crate::text;

text!(pub BotSessionId(1..=100) matching r"^[a-zA-Z0-9][a-zA-Z0-9_-]*$");
text!(pub BotName(1..=32) matching r"^[a-z][a-z0-9_]{0,31}$");
text!(pub BotDisplayName(1..=35, trim));
text!(pub BotDescription(1..=500, trim));
text!(pub BotSoul(1..=20000, trim));
text!(pub BotToolName(1..=50) matching r"^[a-z][a-z0-9_]{0,49}$");
text!(pub BuilderModel(1..=300));
text!(pub BotMessageText(1..=50000));

const HANDLE: &str = "Internal handle for tools, derived from display_name, as venue_scout from Venue Scout";
const DISPLAY_NAME: &str = "The name people see and call the bot by, as Venue Scout or Marlowe";
const DESCRIPTION: &str =
    "One or two sentences on what the bot does; people and bots read it to decide when to involve it";
const SOUL: &str = "Who the bot is, in the second person (You are ...): role, personality, voice, what it should \
    and shouldn't do, how it works with people. Only the lasting core; the bot remembers \
    conversations itself";
const MODEL: &str = "A model name from list_models, or default to follow whichever model is the default";
const TOOLS: &str = "Tool names from list_tools. Leave empty unless the bot needs them";
const BUILTIN_TOOLS: &str = "Leave empty unless the bot needs them. \
    shell: run commands in its computer, to run code; \
    read: read, list and search files in its computer; \
    write: create files and directories in its computer; \
    edit: edit files in its computer; \
    todo_write: keep a plan for long tasks; \
    subagent: do part of the work in a separate conversation; \
    web_fetch: read web pages";
const THINKING: &str = "How long the bot thinks before it answers: one of its model's thinking levels. \
    A higher one suits research, analysis and planning, but is slower. Leave out for the model's default";
const TEMPLATE: &str = "The template this bot started from, from list_templates. The bot gets its skills and the \
    permissions it suggests; everything else comes from the other fields";
const CAN_JOIN_TEAMS: &str = "Whether people can put the bot on teams, where other bots hand it work";

#[schema]
pub enum BotBuiltinTool {
    Shell,
    Read,
    Write,
    Edit,
    TodoWrite,
    Subagent,
    WebFetch,
}

#[schema]
#[derive(Default)]
pub struct BotConfig {
    #[serde(default)]
    pub isolation: IsolationPolicy,
    #[serde(default)]
    #[schemars(description = BUILTIN_TOOLS)]
    pub builtin_tools: Vec<BotBuiltinTool>,
    #[serde(default)]
    #[schemars(description = THINKING)]
    pub thinking: Option<ThinkingLevel>,
}

#[schema]
pub struct BotCreate {
    pub name: BotName,
    #[serde(default)]
    pub display_name: Option<BotDisplayName>,
    pub description: BotDescription,
    pub soul: BotSoul,
    #[serde(default)]
    pub model_id: Option<ModelId>,
    #[serde(default)]
    pub tools: Vec<BotToolName>,
    #[serde(default)]
    pub config: BotConfig,
    #[serde(default)]
    pub avatar: Option<BotAvatar>,
    #[serde(default = "joins_teams")]
    pub can_join_teams: bool,
}

fn joins_teams() -> bool {
    true
}

#[schema]
pub struct BotBuilderCreate {
    #[schemars(description = HANDLE)]
    pub name: BotName,
    #[schemars(description = DISPLAY_NAME)]
    pub display_name: BotDisplayName,
    #[schemars(description = DESCRIPTION)]
    pub description: BotDescription,
    #[schemars(description = SOUL)]
    pub soul: BotSoul,
    #[schemars(description = MODEL)]
    pub model: BuilderModel,
    #[serde(default)]
    #[schemars(description = TOOLS)]
    pub tools: Vec<BotToolName>,
    #[serde(default)]
    pub config: BotConfig,
    pub avatar: BotAvatar,
    #[serde(default)]
    #[schemars(description = TEMPLATE)]
    pub template: Option<BotTemplateName>,
}

#[schema]
pub struct BotBuilderUpdate {
    #[schemars(description = "Handle of the bot to change")]
    pub bot: BotName,
    #[serde(default)]
    #[schemars(description = HANDLE)]
    pub name: Option<BotName>,
    #[serde(default)]
    #[schemars(description = DISPLAY_NAME)]
    pub display_name: Option<BotDisplayName>,
    #[serde(default)]
    #[schemars(description = DESCRIPTION)]
    pub description: Option<BotDescription>,
    #[serde(default)]
    #[schemars(description = SOUL)]
    pub soul: Option<BotSoul>,
    #[serde(default)]
    #[schemars(description = MODEL)]
    pub model: Option<BuilderModel>,
    #[serde(default)]
    #[schemars(description = TOOLS)]
    pub tools: Option<Vec<BotToolName>>,
    #[serde(default)]
    pub config: Option<BotConfig>,
    #[serde(default)]
    pub avatar: Option<BotAvatar>,
    #[serde(default)]
    #[schemars(description = CAN_JOIN_TEAMS)]
    pub can_join_teams: Option<bool>,
}

#[schema]
#[derive(Default)]
pub struct BotProfilePatch {
    #[serde(default)]
    pub name: Option<BotName>,
    #[serde(default)]
    pub display_name: Option<BotDisplayName>,
    #[serde(default)]
    pub description: Option<BotDescription>,
    #[serde(default)]
    pub avatar: Option<BotAvatar>,
}

#[schema]
#[derive(Default)]
pub struct BotPatch {
    #[serde(default)]
    pub name: Option<BotName>,
    #[serde(default)]
    pub display_name: Option<BotDisplayName>,
    #[serde(default)]
    pub description: Option<BotDescription>,
    #[serde(default)]
    pub config: Option<BotConfig>,
    #[serde(default)]
    pub avatar: Option<BotAvatar>,
    #[serde(default)]
    pub soul: Option<BotSoul>,
    #[serde(
        default,
        deserialize_with = "double_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub model_id: Option<Option<ModelId>>,
    #[serde(default)]
    pub tools: Option<Vec<BotToolName>>,
    #[serde(default)]
    pub can_join_teams: Option<bool>,
}

impl From<BotProfilePatch> for BotPatch {
    fn from(profile: BotProfilePatch) -> Self {
        Self {
            name: profile.name,
            display_name: profile.display_name,
            description: profile.description,
            avatar: profile.avatar,
            ..Self::default()
        }
    }
}

#[schema]
pub struct BotDetail {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub soul: String,
    pub model_id: Option<String>,
    pub tools: Vec<String>,
    pub config: BotConfig,
    pub avatar: BotAvatar,
    pub open_to_everyone: bool,
    pub can_join_teams: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[schema]
pub struct BotListItem {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub model_id: Option<String>,
    pub tools: Vec<String>,
    pub config: BotConfig,
    pub avatar: BotAvatar,
    pub open_to_everyone: bool,
    pub can_join_teams: bool,
}

#[schema]
pub struct BotBuilderListItem {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub model: String,
    pub tools: Vec<String>,
    pub config: BotConfig,
    pub avatar: BotAvatar,
    pub can_join_teams: bool,
}

#[schema]
pub struct BotToolListItem {
    pub name: String,
    pub description: String,
}

#[schema]
pub struct BotModelListItem {
    pub name: String,
    pub description: String,
    pub thinking: Vec<ThinkingLevel>,
    pub default_thinking: Option<ThinkingLevel>,
    pub default: bool,
}

#[schema]
pub struct BotMessageCreate {
    #[serde(default)]
    pub session_id: Option<BotSessionId>,
    pub text: BotMessageText,
}

#[schema]
pub enum BotMessageStatus {
    Pending,
    Completed,
    Skipped,
    Failed,
}

#[schema]
pub struct BotMessageDetail {
    pub message_id: Uuid,
    pub session_id: String,
    pub status: BotMessageStatus,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub answered_by: Option<Uuid>,
}
