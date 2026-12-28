use std::sync::LazyLock;

use regex::Regex;

pub struct Rules {
    pub trim: bool,
    pub min: usize,
    pub max: usize,
    pub pattern: Option<LazyLock<Regex>>,
}

impl Rules {
    pub fn apply(&self, text: String) -> Result<String, String> {
        let text = if self.trim { text.trim().to_owned() } else { text };
        let length = text.chars().count();

        if length < self.min || length > self.max {
            return Err(format!("expected {} to {} characters, found {length}", self.min, self.max));
        }

        if text.contains(|letter: char| letter.is_control() && !matches!(letter, '\t' | '\n' | '\r')) {
            return Err("control characters aren't allowed".to_owned());
        }

        match &self.pattern {
            Some(pattern) if !pattern.is_match(&text) => {
                Err(format!("expected a match of {}", pattern.as_str()))
            }
            _ => Ok(text),
        }
    }
}

macro_rules! text {
    ($name:ident($min:literal..=$max:literal, trim: $trim:literal) $(matching $pattern:literal)?) => {
        #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(text: String) -> Result<Self, String> {
                static RULES: $crate::text::Rules = $crate::text::Rules {
                    trim: $trim,
                    min: $min,
                    max: $max,
                    pattern: $crate::text::text!(@pattern $($pattern)?),
                };
                RULES.apply(text).map(Self)
            }
        }

        impl From<$name> for String {
            fn from(text: $name) -> Self {
                text.0
            }
        }

        impl std::ops::Deref for $name {
            type Target = str;

            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl schemars::JsonSchema for $name {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "type": "string",
                    "minLength": $min,
                    "maxLength": $max,
                    $("pattern": $pattern,)?
                })
            }
        }
    };

    (@pattern) => { None };
    (@pattern $pattern:literal) => {
        Some(std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("a valid pattern")))
    };
}

pub(crate) use text;
