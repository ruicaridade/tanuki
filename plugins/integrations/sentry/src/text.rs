use std::sync::LazyLock;

use regex::Regex;

pub struct Rules {
    pub min: usize,
    pub max: usize,
    pub pattern: Option<LazyLock<Regex>>,
}

impl Rules {
    pub fn check(&self, text: String) -> Result<String, String> {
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
    ($name:ident($min:literal..=$max:literal $(, $change:ident)?) $(matching $pattern:literal)?) => {
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(text: String) -> Result<Self, String> {
                static RULES: $crate::text::Rules =
                    $crate::text::Rules { min: $min, max: $max, pattern: $crate::text::pattern!($($pattern)?) };
                $(let text = text.$change();)?
                RULES.check(text).map(Self)
            }
        }

        impl std::str::FromStr for $name {
            type Err = String;

            fn from_str(text: &str) -> Result<Self, String> {
                text.to_owned().try_into()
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

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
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
}

macro_rules! pattern {
    () => {
        None
    };
    ($pattern:literal) => {
        Some(std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("a valid pattern")))
    };
}

pub(crate) use {pattern, text};
