use chrono::{DateTime, Utc};
use tanuki::prelude::*;

use crate::github::Head;
use crate::schema::{PackageDetail, SkillListItem};

pub struct SkillPackage {
    pub id: Uuid,
    pub repository: String,
    pub directory: String,
    pub releases_only: bool,
    pub checked_revision: Option<String>,
    pub credential: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub revision: Option<String>,
    pub available_revision: Option<String>,
    pub available_version: Option<String>,
    pub request_id: Option<Uuid>,
    pub checked_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub skipped: i32,
}

impl SkillPackage {
    pub fn installs_for(&self, user_id: Option<Uuid>) -> bool {
        user_id.is_some() || self.revision.is_none()
    }

    pub fn has_seen(&self, head: &Head) -> bool {
        let revision = Some(head.revision.as_str());
        let seen = [&self.revision, &self.checked_revision].iter().any(|known| known.as_deref() == revision);
        seen && (head.tag.is_none() || [&self.version, &self.available_version].contains(&&head.tag))
    }

    pub fn detail(self, skills: Vec<SkillListItem>) -> PackageDetail {
        PackageDetail {
            id: self.id,
            repository: self.repository,
            directory: self.directory,
            releases_only: self.releases_only,
            authenticated: self.credential.is_some(),
            name: self.name,
            version: self.version,
            revision: self.revision,
            available_revision: self.available_revision,
            available_version: self.available_version,
            refreshing: self.request_id.is_some(),
            checked_at: self.checked_at,
            error: self.error,
            skipped: self.skipped,
            skills,
        }
    }
}

pub struct PackageSkill {
    pub package_id: Uuid,
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

impl From<PackageSkill> for SkillListItem {
    fn from(skill: PackageSkill) -> Self {
        Self { name: skill.name, description: skill.description, enabled: skill.enabled }
    }
}
