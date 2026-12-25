use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

const SHORT_TEXT: usize = 200;
const LONG_TEXT: usize = 1_000;
const LONGEST_LINK: usize = 16_384;
const METHODS: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SignInMethod {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AccountKind {
    pub name: String,
    pub methods: Vec<SignInMethod>,
}

impl AccountKind {
    pub fn is_valid(&self) -> bool {
        let named = |text: &str| !text.trim().is_empty() && text.len() <= SHORT_TEXT;

        named(&self.name)
            && (1..=METHODS).contains(&self.methods.len())
            && self.methods.iter().all(|method| {
                named(&method.id) && named(&method.name) && method.description.len() <= LONG_TEXT
            })
    }

    pub fn offers(&self, method: &str) -> bool {
        self.methods.iter().any(|offered| offered.id == method)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SignInStep {
    pub link: String,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub wants_code: bool,
}

impl SignInStep {
    pub fn is_valid(&self) -> bool {
        self.link.starts_with("https://")
            && self.link.len() <= LONGEST_LINK
            && !self.link.contains(char::is_whitespace)
            && self.code.as_ref().is_none_or(|code| !code.is_empty() && code.len() <= SHORT_TEXT)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountWorker {
    pub version: u8,
    pub workers: Vec<Uuid>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountReport {
    pub worker: AccountWorker,
    pub progress: AccountProgress,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountAction {
    SignIn { method: String },
    SignOut,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountTask {
    pub id: Uuid,
    pub bot: Uuid,
    pub action: AccountAction,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountProgress {
    Working { step: Option<SignInStep> },
    Done,
    Failed { reason: String },
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountReply {
    #[serde(default)]
    pub code: Option<String>,
}
