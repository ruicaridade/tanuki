use chrono::{DateTime, Utc};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Problem {
    pub code: String,
    pub detail: Option<String>,
    pub title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignmentPage {
    pub assignments: Vec<Assignment>,
    pub next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub handle: String,
    pub assigned_phone_number: String,
}

#[derive(Deserialize)]
pub struct Destinations {
    pub destinations: Vec<Destination>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub id: String,
    pub url: String,
    pub status: String,
    pub signing_secret: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RotatedSecret {
    pub signing_secret: Option<String>,
}

#[derive(Deserialize)]
pub struct Sent {
    pub id: String,
}

#[derive(Deserialize)]
pub struct Delivery {
    #[serde(rename = "type")]
    pub kind: String,
    pub data: DeliveryData,
}

#[derive(Deserialize)]
pub struct DeliveryData {
    pub object: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub space: Space,
    pub sent_by: Participant,
    pub received_by: Option<Participant>,
    pub addressed_to: Option<Participant>,
    pub content: Content,
    pub timestamps: Timestamps,
}

#[derive(Deserialize)]
pub struct Space {
    pub id: String,
    pub kind: String,
}

#[derive(Deserialize)]
pub struct Participant {
    pub id: String,
    pub handle: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Timestamps {
    pub received_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    Text {
        text: String,
    },
    Group {
        parts: Vec<Content>,
    },
    Attachment,
    Voice,
    Sticker,
    Poll,
    #[serde(other)]
    Other,
}

impl Content {
    pub fn read(self) -> (String, Vec<String>) {
        let attached = |kind: &str| (String::new(), vec![kind.to_owned()]);

        match self {
            Self::Text { text } => (text, Vec::new()),
            Self::Attachment => attached("a photo or file"),
            Self::Voice => attached("a voice message"),
            Self::Sticker => attached("a sticker"),
            Self::Poll => attached("a poll"),
            Self::Other => (String::new(), Vec::new()),
            Self::Group { parts } => {
                let (texts, attachments): (Vec<_>, Vec<_>) = parts.into_iter().map(Self::read).unzip();
                let texts: Vec<_> = texts.into_iter().filter(|text| !text.is_empty()).collect();
                (texts.join("\n"), attachments.concat())
            }
        }
    }
}
