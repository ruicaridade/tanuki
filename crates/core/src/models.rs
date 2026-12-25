use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::types::Json;
use tanuki::clock::utc_now;
use tanuki::schema::JsonObject;
use tanuki::schema::control::ApprovalDetail;
use tanuki::schema::skill::{BotSkillDetail, BotSkillFileListItem};
use uuid::Uuid;

const SHOWN_ARGUMENTS: usize = 10_000;

#[derive(Clone, Debug, Deserialize)]
pub struct SkillFile {
    pub path: String,
    pub size: i32,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct Skill {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub updated_at: DateTime<Utc>,
    pub files: Json<Vec<SkillFile>>,
}

impl Skill {
    pub fn file(&self, path: &str) -> Option<&SkillFile> {
        self.files.iter().find(|file| file.path == path)
    }

    pub fn detail(self) -> BotSkillDetail {
        let files = self.files.0.into_iter();

        BotSkillDetail {
            name: self.name,
            description: self.description,
            files: files.map(|file| BotSkillFileListItem { path: file.path, size: file.size }).collect(),
            updated_at: self.updated_at,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SkillContent {
    pub content: Vec<u8>,
    pub size: i32,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct Approval {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub request_id: Uuid,
    pub workflow_id: String,
    pub step: String,
    pub tool: String,
    pub arguments: String,
    pub expires_at: DateTime<Utc>,
    pub approved: Option<bool>,
    pub reviewer_id: Option<Uuid>,
    pub confirmers: Vec<Uuid>,
}

impl Approval {
    pub fn may_be_confirmed_by(&self, user_id: Uuid) -> bool {
        self.confirmers.contains(&user_id)
    }

    pub fn covers(&self, tool: &str, arguments: &JsonObject) -> bool {
        self.tool == tool
            && self.expires_at > utc_now()
            && serde_json::from_str::<JsonObject>(&self.arguments)
                .is_ok_and(|approved| approved == *arguments)
    }

    pub fn detail(self) -> ApprovalDetail {
        ApprovalDetail {
            id: self.id,
            request_id: self.request_id,
            tool: self.tool,
            arguments: shorten(self.arguments),
            expires_at: self.expires_at,
            may_allow: self.confirmers.is_empty(),
            approved: self.approved,
        }
    }
}

fn shorten(arguments: String) -> String {
    match arguments.char_indices().nth(SHOWN_ARGUMENTS) {
        Some((end, _)) => {
            let hidden = arguments[end..].chars().count();
            format!("{}… {hidden} more characters aren't shown", &arguments[..end])
        }
        None => arguments,
    }
}
