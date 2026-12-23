use std::sync::LazyLock;

use regex::Regex;

pub struct Rules {
    pub trim: bool,
    pub lowercase: bool,
    pub uppercase: bool,
    pub min: usize,
    pub max: usize,
    pub pattern: Option<LazyLock<Regex>>,
}

impl Rules {
    pub fn apply(&self, text: String) -> Result<String, String> {
        let text = if self.trim { text.trim().to_owned() } else { text };
        let text = if self.lowercase { text.to_lowercase() } else { text };
        let text = if self.uppercase { text.to_uppercase() } else { text };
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

#[macro_export]
macro_rules! text {
    (
        $(#[$meta:meta])*
        $visibility:vis $name:ident($min:literal..=$max:literal $(, $flag:ident)*) $(matching $pattern:literal)?
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, $crate::serde::Serialize, $crate::serde::Deserialize)]
        #[serde(crate = "tanuki::serde", try_from = "String", into = "String")]
        $visibility struct $name(String);

        impl $name {
            fn rules() -> &'static $crate::schema::text::Rules {
                static RULES: $crate::schema::text::Rules = $crate::schema::text::Rules {
                    trim: $crate::text!(@has trim $($flag)*),
                    lowercase: $crate::text!(@has lowercase $($flag)*),
                    uppercase: $crate::text!(@has uppercase $($flag)*),
                    min: $min,
                    max: $max,
                    pattern: $crate::text!(@pattern $($pattern)?),
                };
                &RULES
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            pub fn into_inner(self) -> String {
                self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(text: String) -> ::std::result::Result<Self, String> {
                Self::rules().apply(text).map(Self)
            }
        }

        impl ::std::str::FromStr for $name {
            type Err = String;

            fn from_str(text: &str) -> ::std::result::Result<Self, String> {
                text.to_owned().try_into()
            }
        }

        impl From<$name> for String {
            fn from(text: $name) -> Self {
                text.0
            }
        }

        impl ::std::ops::Deref for $name {
            type Target = str;

            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl $crate::garde::error::PathComponentKind for $name {
            fn component_kind() -> $crate::garde::error::Kind {
                $crate::garde::error::Kind::Key
            }
        }

        impl $crate::schemars::JsonSchema for $name {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> ::std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut $crate::schemars::SchemaGenerator) -> $crate::schemars::Schema {
                $crate::schemars::json_schema!({
                    "type": "string",
                    "minLength": $min,
                    "maxLength": $max,
                    $("pattern": $pattern,)?
                })
            }
        }

        impl $crate::utoipa::PartialSchema for $name {
            fn schema() -> $crate::utoipa::openapi::RefOr<$crate::utoipa::openapi::schema::Schema> {
                $crate::utoipa::openapi::ObjectBuilder::new()
                    .schema_type($crate::utoipa::openapi::schema::Type::String)
                    .min_length(Some($min))
                    .max_length(Some($max))
                    $(.pattern(Some($pattern)))?
                    .into()
            }
        }

        impl $crate::utoipa::ToSchema for $name {}
    };

    (@pattern) => { None };
    (@pattern $pattern:literal) => {
        Some(::std::sync::LazyLock::new(|| $crate::regex::Regex::new($pattern).expect("a valid pattern")))
    };
    (@has trim trim $($rest:ident)*) => { true };
    (@has lowercase lowercase $($rest:ident)*) => { true };
    (@has uppercase uppercase $($rest:ident)*) => { true };
    (@has $wanted:ident $other:ident $($rest:ident)*) => { $crate::text!(@has $wanted $($rest)*) };
    (@has $wanted:ident) => { false };
}

pub use crate::text;

#[cfg(test)]
mod tests {
    use crate::schema::bot::BotMessageText;

    #[test]
    fn text_holds_no_control_characters_besides_tabs_and_line_breaks() {
        assert!("one\ttwo\r\nthree".parse::<BotMessageText>().is_ok());

        for refused in ["one\0two", "one\u{1b}[31mtwo", "one\u{7f}", "one\u{85}two"] {
            assert!(refused.parse::<BotMessageText>().is_err(), "{refused:?}");
        }
    }
}
