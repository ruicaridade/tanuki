use std::io;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use tanuki_provider::programs::{Conversations, Homes, Lines, Opening, Program, Stay};
use tanuki_provider::{
    AccountKind, Accounts, ChatModel, ModelChoice, ModelError, ModelRequest, Provider, SetupError,
    SignInError, SignInPage, Uuid, async_trait,
};
use tempfile::tempdir;
use tokio::fs;
use tokio::time::timeout;

use crate::command::{conversation, open};
use crate::install::install;
use crate::messages::initialize;
use crate::settings::ClaudeCodeSettings;
use crate::sign_in::{account_kind, sign_in, sign_out};
use crate::talk::ClaudeTalk;

const NAME: &str = "Claude Code";
const PRICES: &str = "anthropic";
const SEPARATOR: &str = " · ";
const STARTS_WITHIN: Duration = Duration::from_secs(60);

#[derive(Clone)]
struct Claude {
    program: PathBuf,
    homes: Homes,
}

pub struct ClaudeCode {
    claude: Claude,
    conversations: Conversations<Claude>,
}

impl ClaudeCode {
    pub async fn new(settings: ClaudeCodeSettings) -> Result<Self, SetupError> {
        let ClaudeCodeSettings { program, home } = settings;
        let program = match program {
            Some(program) => program,
            None => install(&home).await.map_err(SetupError::new)?,
        };

        let claude = Claude { program, homes: Homes::new(home) };
        Ok(Self { conversations: Conversations::new(claude.clone()), claude })
    }

    pub async fn from_environment() -> Result<Self, SetupError> {
        Self::new(ClaudeCodeSettings::from_environment().map_err(SetupError::new)?).await
    }
}

impl Claude {
    async fn list_models(&self) -> Result<Vec<ModelChoice>, ModelError> {
        let folder = tempdir().map_err(unusable)?;
        let command = conversation(&self.program, folder.path(), folder.path());
        let mut lines = Lines::start(NAME, command, folder)?;
        lines.write(&initialize(&[])).await?;

        loop {
            let line = lines.read().await?;
            if line["type"] == "control_response" {
                return Ok(choices(&line["response"]["response"]["models"]));
            }
        }
    }
}

#[async_trait]
impl Program for Claude {
    type Talk = ClaudeTalk;

    fn name(&self) -> &'static str {
        NAME
    }

    async fn open(&self, opening: &Opening, stay: Stay) -> Result<ClaudeTalk, ModelError> {
        let home = self.homes.open(opening.bot).await.map_err(unusable)?;
        let folder = tempdir().map_err(unusable)?;
        let instructions = folder.path().join("instructions.md");
        fs::write(&instructions, &opening.instructions).await.map_err(unusable)?;

        let mut command = conversation(&self.program, &home, folder.path());
        open(&mut command, opening, &instructions)?;
        ClaudeTalk::start(Lines::start(NAME, command, stay)?, folder, opening.tools.clone()).await
    }
}

#[async_trait]
impl Provider for ClaudeCode {
    async fn models(&self) -> Result<Vec<ModelChoice>, SetupError> {
        let listed = timeout(STARTS_WITHIN, self.claude.list_models()).await;
        listed.map_err(SetupError::new)?.map_err(SetupError::new)
    }

    fn select(&self, wanted: ModelRequest<'_>) -> Result<ChatModel, ModelError> {
        Ok(ChatModel::from_chat(wanted.model, self.conversations.chat(wanted)).with_price_catalogue(PRICES))
    }

    fn accounts(&self) -> Option<&dyn Accounts> {
        Some(self)
    }
}

#[async_trait]
impl Accounts for ClaudeCode {
    fn kind(&self) -> AccountKind {
        account_kind()
    }

    async fn sign_in(&self, bot: Uuid, method: &str, page: &dyn SignInPage) -> Result<(), SignInError> {
        drop(self.conversations.close(bot).await);
        let home = self.claude.homes.open(bot).await.map_err(unwritable)?;
        let stay = self.conversations.stay(bot).await;
        sign_in(&self.claude.program, &home, method, page, stay).await?;

        drop(self.conversations.close(bot).await);
        Ok(())
    }

    async fn sign_out(&self, bot: Uuid) -> Result<(), SignInError> {
        let _closed = self.conversations.close(bot).await;
        let home = self.claude.homes.open(bot).await.map_err(unwritable)?;
        sign_out(&self.claude.program, &home).await;

        self.claude.homes.erase(bot).await.map_err(unwritable)
    }
}

fn choices(models: &Value) -> Vec<ModelChoice> {
    let mut choices: Vec<ModelChoice> = Vec::new();

    for model in models.as_array().into_iter().flatten() {
        let text = |field: &str| model[field].as_str().unwrap_or_default();
        let id = model["resolvedModel"].as_str().unwrap_or(text("value"));
        if !id.starts_with("claude-") || choices.iter().any(|known| known.model_id == id) {
            continue;
        }

        let described = text("description");
        let (name, summary) = described.split_once(SEPARATOR).unwrap_or((text("displayName"), described));
        let levels = model["supportedEffortLevels"].as_array().into_iter().flatten();
        let choice = ModelChoice {
            name: format!("Claude {}", if name.is_empty() { id } else { name }),
            summary: if summary.is_empty() { String::new() } else { format!("{summary}.") },
            ..id.into()
        };
        choices.push(choice.with_thinking(levels.filter_map(Value::as_str), None));
    }

    choices
}

fn unusable(error: io::Error) -> ModelError {
    ModelError::Disconnected(format!("its folder can't be used: {error}"))
}

fn unwritable(error: io::Error) -> SignInError {
    SignInError::Refused(format!("The worker can't use the folder that keeps the login: {error}"))
}
