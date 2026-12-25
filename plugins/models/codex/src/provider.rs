use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use tanuki_provider::programs::{Conversations, Homes, Opening, Program, Stay};
use tanuki_provider::{
    AccountKind, Accounts, ChatModel, ModelChoice, ModelError, ModelRequest, Provider, SetupError,
    SignInError, SignInPage, Uuid, async_trait,
};
use tempfile::tempdir;
use tokio::fs;
use tokio::time::timeout;

use crate::catalogue::Catalogue;
use crate::command::{codex, conversation};
use crate::server::NAME;
use crate::settings::CodexSettings;
use crate::sign_in::{account_kind, sign_in, sign_out};
use crate::talk::CodexTalk;

const PRICES: &str = "openai";
const STARTS_WITHIN: Duration = Duration::from_secs(60);

#[derive(Clone)]
struct Launcher {
    program: PathBuf,
    homes: Homes,
    catalogue: Catalogue,
}

pub struct Codex {
    launcher: Launcher,
    conversations: Conversations<Launcher>,
}

impl Codex {
    pub async fn new(settings: CodexSettings) -> Result<Self, SetupError> {
        let CodexSettings { program, home } = settings;
        let folder = tempdir().map_err(SetupError::new)?;
        let mut listing = codex(&program, folder.path());
        listing.args(["debug", "models"]).stdin(Stdio::null()).kill_on_drop(true);

        let listed = timeout(STARTS_WITHIN, listing.output()).await;
        let listed = listed.map_err(SetupError::new)?.map_err(SetupError::new)?;
        let catalogue = Catalogue::read(&listed.stdout)
            .ok_or_else(|| SetupError::new("Codex didn't list its models as expected"))?;

        let launcher = Launcher { program, homes: Homes::new(home), catalogue };
        Ok(Self { conversations: Conversations::new(launcher.clone()), launcher })
    }

    pub async fn from_environment() -> Result<Self, SetupError> {
        Self::new(CodexSettings::from_environment().map_err(SetupError::new)?).await
    }
}

#[async_trait]
impl Program for Launcher {
    type Talk = CodexTalk;

    fn name(&self) -> &'static str {
        NAME
    }

    async fn open(&self, opening: &Opening, stay: Stay) -> Result<CodexTalk, ModelError> {
        let home = self.homes.open(opening.bot).await.map_err(unusable)?;
        let folder = tempdir().map_err(unusable)?;
        let catalogue = folder.path().join("models.json");
        fs::write(&catalogue, &self.catalogue.written).await.map_err(unusable)?;

        let command = conversation(&self.program, &home, folder.path(), &catalogue);
        timeout(STARTS_WITHIN, CodexTalk::start(command, folder, opening, stay))
            .await
            .map_err(|_| ModelError::Disconnected("it took too long to start".to_owned()))?
    }
}

#[async_trait]
impl Provider for Codex {
    async fn models(&self) -> Result<Vec<ModelChoice>, SetupError> {
        Ok(self.launcher.catalogue.choices.clone())
    }

    fn select(&self, wanted: ModelRequest<'_>) -> Result<ChatModel, ModelError> {
        let model =
            ChatModel::from_chat(wanted.model, self.conversations.chat(wanted)).with_price_catalogue(PRICES);

        Ok(match self.launcher.catalogue.window(wanted.model) {
            Some(window) => model.with_context_window(window),
            None => model,
        })
    }

    fn accounts(&self) -> Option<&dyn Accounts> {
        Some(self)
    }
}

#[async_trait]
impl Accounts for Codex {
    fn kind(&self) -> AccountKind {
        account_kind()
    }

    async fn sign_in(&self, bot: Uuid, method: &str, page: &dyn SignInPage) -> Result<(), SignInError> {
        drop(self.conversations.close(bot).await);
        let home = self.launcher.homes.open(bot).await.map_err(unwritable)?;
        let stay = self.conversations.stay(bot).await;
        sign_in(&self.launcher.program, &home, method, page, stay).await?;

        drop(self.conversations.close(bot).await);
        Ok(())
    }

    async fn sign_out(&self, bot: Uuid) -> Result<(), SignInError> {
        let _closed = self.conversations.close(bot).await;
        let home = self.launcher.homes.open(bot).await.map_err(unwritable)?;
        sign_out(&self.launcher.program, &home).await;

        self.launcher.homes.erase(bot).await.map_err(unwritable)
    }
}

fn unusable(error: io::Error) -> ModelError {
    ModelError::Disconnected(format!("its folder can't be used: {error}"))
}

fn unwritable(error: io::Error) -> SignInError {
    SignInError::Refused(format!("The worker can't use the folder that keeps the login: {error}"))
}
