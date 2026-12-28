use std::time::Duration;

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

#[derive(Deserialize)]
pub struct Answer<T> {
    pub result: T,
}

#[derive(Deserialize)]
pub struct Refused {
    parameters: Parameters,
}

#[derive(Deserialize)]
struct Parameters {
    retry_after: u64,
}

impl Refused {
    pub fn retry_after(self) -> Option<Duration> {
        Some(self.parameters.retry_after).filter(|seconds| *seconds > 0).map(Duration::from_secs)
    }
}

#[derive(Clone, Deserialize)]
pub struct Me {
    pub id: i64,
    pub username: String,
}

#[derive(Deserialize)]
pub struct Sent {
    pub message_id: i64,
}

#[derive(Deserialize)]
pub struct Update {
    pub update_id: i64,
    pub message: Option<Value>,
}

#[derive(Deserialize)]
pub struct Message {
    pub message_id: i64,
    pub date: i64,
    pub from: Option<Sender>,
    pub chat: Chat,
    #[serde(default)]
    pub message_thread_id: Option<i64>,
    #[serde(default)]
    pub is_topic_message: bool,
    #[serde(alias = "caption")]
    pub text: Option<String>,
    #[serde(default, alias = "caption_entities")]
    pub entities: Vec<Entity>,
    pub reply_to_message: Option<Box<Self>>,
    pub photo: Option<IgnoredAny>,
    pub video: Option<IgnoredAny>,
    pub video_note: Option<IgnoredAny>,
    pub animation: Option<IgnoredAny>,
    pub audio: Option<IgnoredAny>,
    pub voice: Option<IgnoredAny>,
    pub document: Option<IgnoredAny>,
    pub sticker: Option<IgnoredAny>,
    pub location: Option<IgnoredAny>,
    pub contact: Option<IgnoredAny>,
    pub poll: Option<IgnoredAny>,
}

#[derive(Deserialize)]
pub struct Sender {
    pub id: i64,
    pub is_bot: bool,
    pub first_name: String,
    pub last_name: Option<String>,
}

#[derive(Deserialize)]
pub struct Chat {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: ChatKind,
    pub title: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatKind {
    Private,
    Group,
    Supergroup,
    Channel,
}

#[derive(Deserialize)]
pub struct Entity {
    #[serde(rename = "type")]
    pub kind: String,
    pub offset: usize,
    pub length: usize,
    pub user: Option<Sender>,
}

impl Sender {
    pub fn name(&self) -> String {
        let full = [Some(self.first_name.as_str()), self.last_name.as_deref()];
        one_line(&full.into_iter().flatten().collect::<Vec<_>>().join(" "))
    }
}

impl Message {
    pub fn attachments(&self) -> Vec<String> {
        let kinds = [
            ("a photo", self.photo.is_some()),
            ("a video", self.video.is_some() || self.video_note.is_some()),
            ("an animation", self.animation.is_some()),
            ("an audio file", self.audio.is_some()),
            ("a voice message", self.voice.is_some()),
            ("a file", self.document.is_some() && self.animation.is_none()),
            ("a sticker", self.sticker.is_some()),
            ("a location", self.location.is_some()),
            ("a contact", self.contact.is_some()),
            ("a poll", self.poll.is_some()),
        ];
        kinds.into_iter().filter(|(_, present)| *present).map(|(kind, _)| kind.to_owned()).collect()
    }

    pub fn mentions(&self, telegram_id: i64, username: &str) -> bool {
        let Some(text) = &self.text else { return false };
        let units: Vec<u16> = text.encode_utf16().collect();
        let handle = format!("@{username}").to_lowercase();

        self.entities.iter().any(|entity| {
            if entity.kind == "text_mention" {
                return entity.user.as_ref().is_some_and(|user| user.id == telegram_id);
            }

            let end = entity.offset.saturating_add(entity.length);
            let marked = units.get(entity.offset..end).map(String::from_utf16_lossy).unwrap_or_default();

            match entity.kind.as_str() {
                "mention" => marked.to_lowercase() == handle,
                "bot_command" => marked.to_lowercase().ends_with(&handle),
                _ => false,
            }
        })
    }
}

pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect()
}
