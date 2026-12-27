use std::collections::BTreeMap;

use crate::protocol::ThinkingLevel;
use crate::schema::avatar::BotAvatar;
use crate::schema::bot::{BotBuiltinTool, BotDescription, BotDisplayName, BotSoul, BotToolName};
use crate::schema::permission::{Decision, ToolName};
use crate::schema::schema;
use crate::schema::skill::SkillSummary;
use crate::text;

text!(pub BotTemplateName(1..=64) matching r"^[a-z0-9]+(-[a-z0-9]+)*$");

#[schema]
pub struct BotTemplateProfile {
    pub display_name: BotDisplayName,
    pub description: BotDescription,
    pub avatar: BotAvatar,
    #[serde(default)]
    pub thinking: Option<ThinkingLevel>,
    #[serde(default)]
    pub builtin_tools: Vec<BotBuiltinTool>,
    #[serde(default)]
    pub tools: Vec<BotToolName>,
    #[serde(default)]
    #[garde(length(max = 200))]
    pub permissions: BTreeMap<ToolName, Decision>,
}

#[schema]
pub struct BotTemplateListItem {
    pub name: BotTemplateName,
    pub display_name: BotDisplayName,
    pub description: BotDescription,
    pub avatar: BotAvatar,
}

#[schema]
pub struct BotTemplateDetail {
    pub name: BotTemplateName,
    pub profile: BotTemplateProfile,
    pub soul: BotSoul,
    pub skills: Vec<SkillSummary>,
}

#[schema]
pub struct BotTemplateRead {
    #[schemars(description = "Name of the template, from list_templates")]
    pub template: BotTemplateName,
}
