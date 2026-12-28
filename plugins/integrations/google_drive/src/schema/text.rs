use std::sync::LazyLock;

use regex::Regex;

pub struct Rules {
    pub min: usize,
    pub max: usize,
    pub pattern: Option<LazyLock<Regex>>,
}

impl Rules {
    pub fn check(&self, text: &str) -> Result<(), String> {
        let length = text.chars().count();

        if length < self.min || length > self.max {
            return Err(format!("expected {} to {} characters, found {length}", self.min, self.max));
        }

        if text.contains(|letter: char| letter.is_control() && !matches!(letter, '\t' | '\n' | '\r')) {
            return Err("control characters aren't allowed".to_owned());
        }

        match &self.pattern {
            Some(pattern) if !pattern.is_match(text) => {
                Err(format!("expected a match of {}", pattern.as_str()))
            }
            _ => Ok(()),
        }
    }
}

macro_rules! text {
    ($visibility:vis $name:ident($min:literal..=$max:literal) $(matching $pattern:literal)?) => {
        #[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
        #[serde(try_from = "String")]
        $visibility struct $name(String);

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(text: String) -> ::std::result::Result<Self, String> {
                static RULES: $crate::schema::text::Rules = $crate::schema::text::Rules {
                    min: $min,
                    max: $max,
                    pattern: $crate::schema::text::text!(@pattern $($pattern)?),
                };

                RULES.check(&text)?;
                Ok(Self(text))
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

        impl schemars::JsonSchema for $name {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> ::std::borrow::Cow<'static, str> {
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
        Some(::std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("a valid pattern")))
    };
}

pub(crate) use text;
