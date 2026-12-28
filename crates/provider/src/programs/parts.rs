use tanuki_protocol::{Image, ToolContent};

use crate::message::{ToolResult, UserContent};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Text(String),
    Image { media_type: String, data: String },
}

impl Part {
    pub fn of_result(result: &ToolResult) -> Vec<Self> {
        let part = |content: &ToolContent| match content {
            ToolContent::Text { text } => Self::Text(text.clone()),
            ToolContent::Json { value } => Self::Text(value.to_string()),
            ToolContent::Image(image) => image.into(),
        };

        result.content.iter().map(part).collect()
    }

    pub fn of_user(content: &UserContent) -> Option<Self> {
        match content {
            UserContent::Text { text } => Some(Self::Text(text.clone())),
            UserContent::Image(image) => Some(image.into()),
            UserContent::ToolResult(_) => None,
        }
    }
}

impl From<&Image> for Part {
    fn from(image: &Image) -> Self {
        Self::Image { media_type: image.media_type.mime().to_owned(), data: image.encoded().to_owned() }
    }
}
