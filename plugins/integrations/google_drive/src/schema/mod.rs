mod comments;
mod connection;
mod files;
mod subscription;
pub mod text;
mod word;

use garde::Validate;
use schemars::JsonSchema;
use serde::Deserialize;
use text::text;

pub use comments::*;
pub use connection::*;
pub use files::*;
pub use subscription::*;
pub use word::*;

const ID: &str = "A Google Drive file, folder or shared drive id, as in its URL";

text!(pub GoogleId(1..=200) matching r"^[A-Za-z0-9_-]{1,200}$");
text!(pub GoogleEmail(3..=320) matching r"^[^@\s]{1,64}@[^@\s]{1,255}$");
text!(pub FileName(1..=200));
text!(pub WorkspacePath(1..=500));

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct NoInput {}
