use chrono::{DateTime, Utc};

use crate::schema::schema;
use crate::text;

text!(pub SkillName(1..=64) matching r"^[a-z0-9]+(-[a-z0-9]+)*$");
text!(pub SkillPath(1..=255));

const NAME: &str = "The skill's name: lowercase letters and numbers, separated by single hyphens";
const PATH: &str = "Path of the file inside the skill's folder, such as SKILL.md or references/guide.md";
const TEXT: &str = "The whole file. SKILL.md starts with YAML frontmatter between --- lines holding name \
    (the skill's name) and description (what the skill does and when to use it)";

#[schema]
#[derive(Default)]
pub enum SkillScope {
    #[default]
    All,
    Connected,
}

#[schema]
pub struct SkillSummary {
    pub name: String,
    pub description: String,
}

#[schema]
pub struct SkillGroup {
    #[serde(default)]
    pub plugin: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub scope: SkillScope,
    pub skills: Vec<SkillSummary>,
}

#[schema]
pub struct BotSkillFileListItem {
    pub path: String,
    pub size: i32,
}

#[schema]
pub struct BotSkillDetail {
    pub name: String,
    pub description: String,
    pub files: Vec<BotSkillFileListItem>,
    pub updated_at: DateTime<Utc>,
}

#[schema]
pub struct BotSkillFileDetail {
    pub skill: String,
    pub path: String,
    pub size: i32,
    pub text: String,
}

#[schema]
pub struct BotSkillFileRead {
    #[schemars(description = NAME)]
    pub skill: SkillName,
    #[schemars(description = PATH)]
    pub path: SkillPath,
}

#[schema]
pub struct BotSkillFileWrite {
    #[schemars(description = NAME)]
    pub skill: SkillName,
    #[schemars(description = PATH)]
    pub path: SkillPath,
    #[schemars(description = TEXT)]
    pub text: String,
}

#[schema]
pub struct BotSkillFileImport {
    #[schemars(description = NAME)]
    pub skill: SkillName,
    #[schemars(description = PATH)]
    pub path: SkillPath,
    #[schemars(description = "Path of the file in your workspace, such as template.docx")]
    pub source: String,
}

#[schema]
pub struct BotSkillFileExport {
    #[schemars(description = NAME)]
    pub skill: SkillName,
    #[schemars(description = PATH)]
    pub path: SkillPath,
    #[serde(default)]
    #[schemars(description = "Where to put the copy in your workspace; omit to use the file's name")]
    pub destination: Option<String>,
}

#[schema]
pub struct BotSkillFileDelete {
    #[schemars(description = NAME)]
    pub skill: SkillName,
    #[schemars(description = PATH)]
    pub path: SkillPath,
}

#[schema]
pub struct BotSkillDelete {
    #[schemars(description = NAME)]
    pub skill: SkillName,
}

#[schema]
pub struct BotSkillFileExportDetail {
    pub skill: String,
    pub path: String,
    pub destination: String,
    pub size: i32,
}

#[schema]
pub struct SkillFileDetail {
    pub text: String,
    pub version: DateTime<Utc>,
}

#[schema]
#[serde(untagged)]
pub enum SkillFileVersion {
    Known(DateTime<Utc>),
    New(NewFile),
}

#[schema]
pub enum NewFile {
    New,
}

#[schema]
pub struct SkillFileUpdate {
    pub text: String,
    pub version: SkillFileVersion,
}
