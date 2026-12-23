use tanuki::prelude::*;
use tanuki::schema::text::text;
use url::Url;

const REFERENCE: &str = "An element's ref from the page snapshot, as e12 from [ref=e12]";

text!(pub ElementReference(1..=32) matching r"^[a-z0-9]+$");
text!(pub KeyPress(1..=50));

#[schema]
pub struct PageOpen {
    #[garde(skip)]
    #[schemars(with = "String", extend("format" = "uri"))]
    #[schema(value_type = String)]
    pub url: Url,
}

#[schema]
pub struct ElementClick {
    #[serde(rename = "ref")]
    #[schemars(description = REFERENCE)]
    pub reference: ElementReference,
}

#[schema]
pub struct TextEntry {
    #[serde(rename = "ref")]
    #[schemars(description = REFERENCE)]
    pub reference: ElementReference,
    #[garde(length(chars, max = 10000))]
    pub text: String,
    #[serde(default)]
    #[schemars(description = "Press Enter after typing")]
    pub submit: bool,
}

#[schema]
pub struct KeyEntry {
    #[schemars(
        description = "A key or chord in Playwright notation, as Enter, Escape, ArrowDown or Control+A"
    )]
    pub key: KeyPress,
}

#[schema]
pub struct PageDetail {
    pub url: String,
    pub title: String,
    pub snapshot: String,
    pub truncated: bool,
}
