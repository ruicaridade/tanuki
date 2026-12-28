use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

pub const READ_TOOL: &str = "read";
pub const LIST_TOOL: &str = "list";
pub const SEARCH_TOOL: &str = "search";
pub const WRITE_TOOL: &str = "write";
pub const EDIT_TOOL: &str = "edit";
pub const MOST_LINES: usize = 2_000;
pub const MOST_OUTPUT_BYTES: usize = 50 * 1024;
pub const MOST_TEXT_BYTES: u64 = 16 * 1024 * 1024;
pub const MOST_IMAGE_BYTES: u64 = 5 * 1024 * 1024 / 4 * 3;
pub const MOST_MATCHES: usize = 200;
pub const MOST_MATCHED_FILES: usize = 1_000;

const UNSIGNED_END: f64 = 18_446_744_073_709_551_616.0;
const SIGNED_START: f64 = -9_223_372_036_854_775_808.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageType {
    Png,
    Jpeg,
    Gif,
    Webp,
    Heic,
    Heif,
    Svg,
}

impl ImageType {
    pub const fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Heic => "image/heic",
            Self::Heif => "image/heif",
            Self::Svg => "image/svg+xml",
        }
    }

    pub fn from_mime(mime: &str) -> Option<Self> {
        let every = [Self::Png, Self::Jpeg, Self::Gif, Self::Webp, Self::Heic, Self::Heif, Self::Svg];
        every.into_iter().find(|kind| kind.mime() == mime)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "type", content = "value")]
pub enum ImageData {
    Base64(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Image {
    pub data: ImageData,
    pub media_type: ImageType,
}

impl Image {
    pub fn base64(media_type: ImageType, data: impl Into<String>) -> Self {
        Self { data: ImageData::Base64(data.into()), media_type }
    }

    pub fn encoded(&self) -> &str {
        let ImageData::Base64(data) = &self.data;
        data
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "type")]
pub enum ToolContent {
    Text { text: String },
    Json { value: Value },
    Image(Image),
}

impl ToolContent {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "status", content = "value")]
pub enum FileToolReply {
    Success(Vec<ToolContent>),
    Error(FileToolError),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileToolError {
    pub kind: FileToolErrorKind,
    pub message: String,
    pub model_output: Vec<ToolContent>,
    pub code: Option<String>,
    pub http_status: Option<u16>,
    pub refusal: bool,
    pub retryable: Option<bool>,
}

impl FileToolError {
    pub fn new(kind: FileToolErrorKind, message: impl Into<String>) -> Self {
        let message = message.into();

        Self {
            kind,
            model_output: vec![ToolContent::text(&message)],
            message,
            code: None,
            http_status: None,
            refusal: false,
            retryable: (kind != FileToolErrorKind::Other).then_some(false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileToolErrorKind {
    InvalidArgs,
    NotFound,
    PermissionDenied,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadArguments {
    #[schemars(description = "The file to read.")]
    pub path: String,
    #[schemars(description = "The first line to read, from 1.")]
    pub offset: Option<usize>,
    #[schemars(description = "How many lines to read.")]
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListArguments {
    #[schemars(description = "The directory to list; default the current directory.")]
    pub path: Option<String>,
    #[schemars(
        description = "How many levels down to list: 1 lists the directory's own entries; default every level."
    )]
    pub depth: Option<usize>,
    #[schemars(description = "Only files matching this glob, such as `*.rs`.")]
    pub glob: Option<String>,
    #[serde(default)]
    #[schemars(
        description = "Also hidden files and directories (named with a leading `.`), such as `.github/`; files git ignores stay out."
    )]
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchArguments {
    #[schemars(description = "The regular expression; with `files`, empty lists every file.")]
    pub pattern: String,
    #[schemars(description = "The directory or file to search; default the current directory.")]
    pub path: Option<String>,
    #[schemars(description = "Only files matching this glob, such as `*.rs`.")]
    pub glob: Option<String>,
    #[serde(default)]
    #[schemars(
        description = "Also hidden files and directories (named with a leading `.`), such as `.github/`; files git ignores stay out."
    )]
    pub hidden: bool,
    #[serde(default)]
    #[schemars(description = "Only the paths of the files with a match, one per line.")]
    pub files: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WriteArguments {
    #[schemars(description = "The file to write.")]
    pub path: String,
    #[schemars(description = "The whole new content.")]
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditArguments {
    #[schemars(description = "The file to edit.")]
    pub path: String,
    #[schemars(
        description = "The replacements, in order: each matches the text the ones before it left.",
        length(min = 1)
    )]
    pub edits: Vec<Replacement>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Replacement {
    #[schemars(description = "The text to replace, copied from the file.")]
    pub old_text: String,
    #[schemars(description = "The replacement.")]
    pub new_text: String,
    #[serde(default)]
    #[schemars(description = "Replace every match instead of exactly one.")]
    pub replace_all: bool,
}

pub fn read_arguments<Arguments: DeserializeOwned>(
    arguments: &Value,
) -> Result<Arguments, serde_json::Error> {
    serde_json::from_str(&arguments.to_string()).or_else(|error| {
        if arguments.is_null() {
            return serde_json::from_value(Value::Object(Map::new())).map_err(|_| error);
        }

        let mut whole = arguments.clone();
        if use_integers(&mut whole) { serde_json::from_value(whole) } else { Err(error) }
    })
}

fn use_integers(value: &mut Value) -> bool {
    match value {
        Value::Number(number) => {
            let Some(integer) = number.as_f64().filter(|_| number.is_f64()).and_then(integer) else {
                return false;
            };
            *number = integer;
            true
        }
        Value::Array(items) => items.iter_mut().fold(false, |any, item| use_integers(item) | any),
        Value::Object(fields) => fields.values_mut().fold(false, |any, field| use_integers(field) | any),
        Value::Null | Value::Bool(_) | Value::String(_) => false,
    }
}

fn integer(float: f64) -> Option<Number> {
    if float.fract() != 0.0 {
        return None;
    }

    if (0.0..UNSIGNED_END).contains(&float) {
        Some((float as u64).into())
    } else if (SIGNED_START..0.0).contains(&float) {
        Some((float as i64).into())
    } else {
        None
    }
}
