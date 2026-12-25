use base64::prelude::{BASE64_STANDARD, Engine};
use rig_core::message::{
    DocumentSourceKind, Image, ImageMediaType, MimeType, ToolResult, ToolResultContent, UserContent,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Text(String),
    Image { media_type: String, data: String },
}

impl Part {
    pub fn of_result(result: &ToolResult) -> Vec<Self> {
        let part = |content: &ToolResultContent| match content {
            ToolResultContent::Image(image) => image.into(),
            other => Self::Text(other.to_text("")),
        };

        result.content.iter().map(part).collect()
    }

    pub fn of_user(content: &UserContent) -> Option<Self> {
        match content {
            UserContent::Text(text) => Some(Self::Text(text.text.clone())),
            UserContent::Image(image) => Some(image.into()),
            UserContent::ToolResult(_) => None,
            UserContent::Audio(_) | UserContent::Video(_) | UserContent::Document(_) => {
                Some(Self::Text("[A file this model can't read]".to_owned()))
            }
        }
    }
}

impl From<&Image> for Part {
    fn from(image: &Image) -> Self {
        let data = match &image.data {
            DocumentSourceKind::Base64(data) => data.clone(),
            DocumentSourceKind::Raw(bytes) => BASE64_STANDARD.encode(bytes),
            DocumentSourceKind::Url(url) => return Self::Text(format!("[An image at {url}]")),
            _ => return Self::Text("[An image this model can't read]".to_owned()),
        };
        let media_type = image.media_type.as_ref().unwrap_or(&ImageMediaType::PNG);

        Self::Image { media_type: media_type.to_mime_type().to_owned(), data }
    }
}
