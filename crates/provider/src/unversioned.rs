use serde::Deserialize;
use serde_json::{Map, Value};
use tanuki_protocol::{Image, ImageType, ToolContent};

use crate::message::{AssistantContent, AssistantMessage, Message, ToolCall, ToolResult, UserContent};

const ATTACHMENT: &str = "[attachment]";

type Vendor = Map<String, Value>;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase", tag = "role")]
enum SavedMessage {
    User {
        content: Vec<Asked>,
    },
    Assistant {
        content: Vec<Replied>,
        #[serde(flatten)]
        vendor: Vendor,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase", tag = "type")]
enum Asked {
    Text {
        text: String,
    },
    Image(SavedImage),
    ToolResult {
        call: CallId,
        name: String,
        content: Vec<Returned>,
        #[serde(default)]
        is_error: bool,
    },
    #[serde(other)]
    Attachment,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase", tag = "type")]
enum Returned {
    Text { text: String },
    Json { value: Value },
    Image(SavedImage),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase", tag = "type")]
enum Replied {
    Text {
        text: String,
        #[serde(flatten)]
        vendor: Vendor,
    },
    Reasoning {
        text: String,
        #[serde(default)]
        redacted: bool,
        #[serde(flatten)]
        vendor: Vendor,
    },
    ToolCall {
        id: CallId,
        function: Function,
        #[serde(flatten)]
        vendor: Vendor,
    },
    Image(Vendor),
    Opaque(Vendor),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum CallId {
    Provider(String),
    Local(String),
}

#[derive(Deserialize)]
struct Function {
    name: String,
    arguments: Map<String, Value>,
    invalid_arguments: Option<String>,
}

#[derive(Deserialize)]
struct SavedImage {
    data: ImageSource,
    media_type: Option<ImageType>,
}

#[derive(Deserialize)]
struct ImageSource {
    #[serde(rename = "type")]
    kind: String,
    value: Option<Value>,
}

pub fn message(saved: Value) -> Result<Message, serde_json::Error> {
    Ok(match SavedMessage::deserialize(saved)? {
        SavedMessage::User { content } => {
            Message::User { content: content.into_iter().map(Asked::converted).collect() }
        }
        SavedMessage::Assistant { content, vendor } => Message::Assistant(AssistantMessage {
            content: content.into_iter().map(Replied::converted).collect(),
            vendor: kept(vendor),
        }),
    })
}

impl Asked {
    fn converted(self) -> UserContent {
        match self {
            Self::Text { text } => UserContent::Text { text },
            Self::Image(image) => {
                image.converted().map_or_else(|| UserContent::text(ATTACHMENT), UserContent::Image)
            }
            Self::ToolResult {
                call: CallId::Provider(call) | CallId::Local(call),
                name,
                content,
                is_error,
            } => {
                let content = content.into_iter().map(Returned::converted).collect();
                UserContent::ToolResult(ToolResult { call, name, content, is_error })
            }
            Self::Attachment => UserContent::text(ATTACHMENT),
        }
    }
}

impl Returned {
    fn converted(self) -> ToolContent {
        match self {
            Self::Text { text } => ToolContent::Text { text },
            Self::Json { value } => ToolContent::Json { value },
            Self::Image(image) => {
                image.converted().map_or_else(|| ToolContent::text(ATTACHMENT), ToolContent::Image)
            }
        }
    }
}

impl Replied {
    fn converted(self) -> AssistantContent {
        match self {
            Self::Text { text, vendor } => AssistantContent::Text { text, vendor: kept(vendor) },
            Self::Reasoning { text, redacted, vendor } => {
                AssistantContent::Reasoning { text, redacted, vendor: kept(vendor) }
            }
            Self::ToolCall { id, function, mut vendor } => {
                let id = match id {
                    CallId::Provider(id) => id,
                    CallId::Local(id) => {
                        vendor.insert("local".to_owned(), true.into());
                        id
                    }
                };
                let Function { name, arguments, invalid_arguments } = function;
                AssistantContent::ToolCall(ToolCall {
                    id,
                    name,
                    arguments,
                    invalid_arguments,
                    vendor: kept(vendor),
                })
            }
            Self::Image(vendor) => opaque("image", vendor),
            Self::Opaque(vendor) => opaque("opaque", vendor),
        }
    }
}

impl SavedImage {
    fn converted(self) -> Option<Image> {
        match (self.data.kind.as_str(), self.data.value) {
            ("base64" | "string", Some(Value::String(data))) => {
                Some(Image::base64(self.media_type.unwrap_or(ImageType::Png), data))
            }
            _ => None,
        }
    }
}

fn opaque(kind: &str, mut vendor: Vendor) -> AssistantContent {
    vendor.insert("type".to_owned(), kind.into());
    AssistantContent::Opaque { vendor: vendor.into() }
}

fn kept(vendor: Vendor) -> Option<Value> {
    (!vendor.is_empty()).then(|| vendor.into())
}
