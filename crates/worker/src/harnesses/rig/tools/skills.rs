use std::collections::BTreeMap;
use std::sync::Arc;

use base64::prelude::{BASE64_STANDARD, Engine};
use rig_core::tool::{Tool, ToolContext, ToolExecutionError, args_schema};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::skills::SkillError;

const MANUAL: &str = "SKILL.md";
const FENCE: &str = "---";

#[derive(Clone, Default)]
pub struct SkillLibrary {
    skills: Arc<BTreeMap<String, Skill>>,
    folder: Option<String>,
}

#[derive(Default)]
struct Skill {
    description: String,
    files: BTreeMap<String, Vec<u8>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Frontmatter {
    description: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillFile {
    name: String,
    path: Option<String>,
}

impl SkillLibrary {
    pub fn open(files: &BTreeMap<String, String>, folder: Option<String>) -> Result<Self, SkillError> {
        let mut skills: BTreeMap<String, Skill> = BTreeMap::new();

        for (path, encoded) in files {
            let (name, file) = path.split_once('/').ok_or_else(|| SkillError::Path(path.clone()))?;
            let content = BASE64_STANDARD.decode(encoded).map_err(|_| SkillError::Encoding(path.clone()))?;

            let skill = skills.entry(name.to_owned()).or_default();
            if file == MANUAL {
                skill.description = description(&String::from_utf8_lossy(&content));
            }
            skill.files.insert(file.to_owned(), content);
        }

        Ok(Self { skills: Arc::new(skills), folder })
    }

    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
    }

    pub fn catalogue(&self) -> String {
        let skills: Vec<String> =
            self.skills.iter().map(|(name, skill)| format!("- {name}: {}", skill.description)).collect();

        format!(
            "\n\nThese skills hold instructions for particular tasks. Read a skill with `read_skill` before you \
             start a task it covers.\n{}",
            skills.join("\n")
        )
    }
}

fn description(manual: &str) -> String {
    manual
        .strip_prefix(FENCE)
        .and_then(|rest| rest.split_once("\n---"))
        .and_then(|(header, _)| serde_norway::from_str::<Frontmatter>(header).ok())
        .unwrap_or_default()
        .description
}

impl Tool for SkillLibrary {
    const NAME: &'static str = "read_skill";
    type Args = SkillFile;
    type Output = String;
    type Error = ToolExecutionError;

    fn description(&self) -> String {
        "Read a skill's instructions, or with `path` another file of the skill.".to_owned()
    }

    fn parameters(&self) -> Value {
        args_schema::<SkillFile>()
    }

    async fn call(&self, _: &mut ToolContext, wanted: SkillFile) -> Result<String, ToolExecutionError> {
        let skill = self.skills.get(&wanted.name).ok_or_else(|| {
            ToolExecutionError::not_found(format!("There is no skill named {}", wanted.name))
        })?;
        let path = wanted.path.as_deref().unwrap_or(MANUAL);
        let content = skill
            .files
            .get(path)
            .ok_or_else(|| ToolExecutionError::not_found(format!("{} has no file {path}", wanted.name)))?;

        let mut text = String::from_utf8(content.clone())
            .map_err(|_| ToolExecutionError::invalid_args(format!("{path} isn't a text file")))?;
        if path == MANUAL {
            let others: Vec<&str> =
                skill.files.keys().map(String::as_str).filter(|file| *file != MANUAL).collect();
            if !others.is_empty() {
                text.push_str(&format!("\n\nOther files of this skill: {}", others.join(", ")));

                if let Some(folder) = &self.folder {
                    let name = &wanted.name;
                    text.push_str(&format!("\nOn your computer they are in {folder}/{name}"));
                }
            }
        }

        Ok(text)
    }
}
