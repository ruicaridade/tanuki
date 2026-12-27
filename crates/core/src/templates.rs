use std::collections::{BTreeMap, BTreeSet};

use bytes::Bytes;
use include_dir::{Dir, include_dir};
use tanuki::prelude::*;
use tanuki::schema::bot::BotSoul;
use tanuki::schema::skill::SkillSummary;
use tanuki::schema::template::{BotTemplateDetail, BotTemplateListItem, BotTemplateName, BotTemplateProfile};
use tanuki::schema::validate;
use tanuki::skills::{SKILL_FILE, SkillDirectory, describe, read_document};

pub const TEMPLATE_FILE: &str = "BOT.md";
const SKILLS: &str = "skills";

static BUNDLED: Dir = include_dir!("$CARGO_MANIFEST_DIR/templates");

#[derive(Debug, thiserror::Error, Failure)]
#[error("the bot template '{template}' can't be used: {reason}")]
#[failure(name = "BotTemplateError")]
pub struct TemplateError {
    pub template: String,
    pub reason: String,
}

#[derive(Debug, thiserror::Error, Failure)]
#[error("no bot template is named '{name}'")]
#[failure(status = NOT_FOUND, name = "BotTemplateNotFoundError")]
struct TemplateNotFound {
    name: BotTemplateName,
}

pub type SkillFiles = BTreeMap<String, Vec<u8>>;

#[derive(Clone)]
pub struct Template {
    pub name: BotTemplateName,
    pub profile: BotTemplateProfile,
    pub soul: BotSoul,
    pub skills: BTreeMap<String, SkillFiles>,
}

#[derive(Clone, Default)]
pub struct Templates(BTreeMap<BotTemplateName, Template>);

impl Templates {
    pub async fn bundled() -> Result<Self> {
        Ok(Self::read(&SkillDirectory::embedded(&BUNDLED).load().await?.files)?)
    }

    pub fn read(files: &BTreeMap<String, Bytes>) -> Result<Self, TemplateError> {
        let mut folders: BTreeMap<&str, BTreeMap<&str, &Bytes>> = BTreeMap::new();

        for (path, content) in files {
            if let Some((folder, path)) = path.split_once('/').filter(|(folder, _)| !folder.starts_with('.'))
            {
                folders.entry(folder).or_default().insert(path, content);
            }
        }

        let templates = folders.into_iter().map(|(folder, files)| {
            let template = Template::read(folder, &files)
                .map_err(|reason| TemplateError { template: folder.to_owned(), reason })?;
            Ok((template.name.clone(), template))
        });
        Ok(Self(templates.collect::<Result<_, _>>()?))
    }

    pub fn extend(&mut self, more: Self) {
        self.0.extend(more.0);
    }

    pub fn without_skills(mut self, shared: &BTreeSet<String>) -> Self {
        for template in self.0.values_mut() {
            template.skills.retain(|skill, _| !shared.contains(skill));
        }

        self
    }

    pub fn list(&self) -> Vec<BotTemplateListItem> {
        self.0.values().map(Template::list_item).collect()
    }

    pub fn get(&self, name: &BotTemplateName) -> Result<&Template> {
        Ok(self.0.get(name).ok_or_else(|| TemplateNotFound { name: name.clone() })?)
    }
}

impl Template {
    fn read(name: &str, files: &BTreeMap<&str, &Bytes>) -> Result<Self, String> {
        let document = files.get(TEMPLATE_FILE).ok_or_else(|| format!("it has no {TEMPLATE_FILE}"))?;
        let (profile, soul) = read_document::<BotTemplateProfile>(document)?;
        validate(&profile).map_err(|error| error.to_string())?;

        let mut skills: BTreeMap<String, SkillFiles> = BTreeMap::new();

        for (path, content) in files {
            if let Some((SKILLS, path)) = path.split_once('/')
                && let Some((skill, path)) = path.split_once('/')
                && !skill.starts_with('.')
            {
                skills.entry(skill.to_owned()).or_default().insert(path.to_owned(), content.to_vec());
            }
        }

        let template = Self { name: name.parse()?, profile, soul: soul.parse()?, skills };
        template.summaries().map_err(|error| error.to_string())?;
        Ok(template)
    }

    pub fn detail(&self) -> Result<BotTemplateDetail> {
        Ok(BotTemplateDetail {
            name: self.name.clone(),
            profile: self.profile.clone(),
            soul: self.soul.clone(),
            skills: self.summaries()?,
        })
    }

    fn list_item(&self) -> BotTemplateListItem {
        BotTemplateListItem {
            name: self.name.clone(),
            display_name: self.profile.display_name.clone(),
            description: self.profile.description.clone(),
            avatar: self.profile.avatar.clone(),
        }
    }

    fn summaries(&self) -> Result<Vec<SkillSummary>> {
        let summaries = self.skills.iter().map(|(name, files)| {
            let manifest = files.get(SKILL_FILE).map(Vec::as_slice).unwrap_or_default();
            Ok(SkillSummary { name: name.clone(), description: describe(name, manifest)? })
        });
        summaries.collect()
    }
}
