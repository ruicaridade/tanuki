pub mod access;
pub mod avatar;
pub mod bot;
pub mod channel;
pub mod connection;
pub mod control;
pub mod conversation;
pub mod hook;
pub mod identity;
pub mod mcp;
pub mod model;
pub mod permission;
pub mod settings;
pub mod skill;
pub mod subscription;
pub mod template;
pub mod text;
pub mod turn;
pub mod workflow;

use garde::Validate;
use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, SchemaGenerator};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::error::{Failure, Result};

pub use tanuki_macros::schema;

pub type JsonObject = Map<String, Value>;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct Problem {
    pub loc: Vec<String>,
    pub msg: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, thiserror::Error, Failure)]
#[error("{}", describe(problems))]
#[failure(status = UNPROCESSABLE_ENTITY, name = "ValidationError")]
pub struct Invalid {
    pub problems: Vec<Problem>,
}

impl Invalid {
    pub fn new(field: &str, message: impl Into<String>) -> Self {
        Self { problems: vec![Problem::new(field, message.into(), "value_error")] }
    }
}

impl Problem {
    fn new(path: &str, msg: String, kind: &str) -> Self {
        let loc = path.split(['.', '[', ']']).filter(|part| !part.is_empty()).map(str::to_owned).collect();
        Self { loc, msg, kind: kind.to_owned() }
    }
}

fn describe(problems: &[Problem]) -> String {
    let lines = problems.iter().map(|problem| match problem.loc.join(".") {
        path if path.is_empty() => problem.msg.clone(),
        path => format!("{path}: {}", problem.msg),
    });
    lines.collect::<Vec<_>>().join("; ")
}

pub fn json_schema<T: JsonSchema>() -> Value {
    describe_type::<T>(SchemaSettings::draft2020_12())
}

pub fn result_schema<T: JsonSchema>() -> Value {
    describe_type::<T>(SchemaSettings::draft2020_12().for_serialize())
}

fn describe_type<T: JsonSchema>(settings: SchemaSettings) -> Value {
    let settings = settings.with(|settings| settings.meta_schema = None);
    SchemaGenerator::new(settings).into_root_schema_for::<T>().to_value()
}

pub fn parse<T>(value: Value) -> Result<T>
where
    T: DeserializeOwned + Validate<Context = ()>,
{
    let parsed: T = serde_path_to_error::deserialize(value).map_err(|error| Invalid {
        problems: vec![Problem::new(&error.path().to_string(), error.inner().to_string(), "invalid")],
    })?;

    validate(&parsed)?;
    Ok(parsed)
}

pub fn validate(value: &impl Validate<Context = ()>) -> Result {
    value.validate().map_err(|report| Invalid {
        problems: report
            .iter()
            .map(|(path, error)| Problem::new(&path.to_string(), error.to_string(), "value_error"))
            .collect(),
    })?;

    Ok(())
}

#[macro_export]
macro_rules! stored_by_name {
    ($($kind:ty),+ $(,)?) => {
        $(
            impl $crate::sqlx::Type<$crate::sqlx::Postgres> for $kind {
                fn type_info() -> $crate::sqlx::postgres::PgTypeInfo {
                    <str as $crate::sqlx::Type<$crate::sqlx::Postgres>>::type_info()
                }

                fn compatible(info: &$crate::sqlx::postgres::PgTypeInfo) -> bool {
                    <str as $crate::sqlx::Type<$crate::sqlx::Postgres>>::compatible(info)
                }
            }

            impl $crate::sqlx::Encode<'_, $crate::sqlx::Postgres> for $kind {
                fn encode_by_ref(
                    &self,
                    buffer: &mut $crate::sqlx::postgres::PgArgumentBuffer,
                ) -> std::result::Result<$crate::sqlx::encode::IsNull, $crate::sqlx::error::BoxDynError> {
                    let name = self.to_string().to_uppercase();
                    <String as $crate::sqlx::Encode<$crate::sqlx::Postgres>>::encode_by_ref(&name, buffer)
                }
            }

            impl<'r> $crate::sqlx::Decode<'r, $crate::sqlx::Postgres> for $kind {
                fn decode(
                    value: $crate::sqlx::postgres::PgValueRef<'r>,
                ) -> std::result::Result<Self, $crate::sqlx::error::BoxDynError> {
                    let name = <&str as $crate::sqlx::Decode<$crate::sqlx::Postgres>>::decode(value)?;
                    Ok(name.to_lowercase().parse()?)
                }
            }
        )+
    };
}
