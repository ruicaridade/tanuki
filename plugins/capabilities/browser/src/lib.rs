mod errors;
mod queries;
mod remote;
mod schema;
mod settings;
mod tab;
mod tools;

use std::sync::LazyLock;
use std::time::Duration;

use include_dir::{Dir, include_dir};
use serde_json::json;
use tanuki::prelude::*;
use tanuki::prompts::Prompts;
use tanuki::settings::from_env;
use tokio::sync::Mutex;

use crate::remote::RemoteBrowser;
use crate::tab::BrowserTab;
use crate::tools::BrowserTool;

const NAME: &str = "browser";

static MIGRATIONS: Migrator = sqlx::migrate!();
static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));

#[plugin("browser")]
#[derive(Default)]
pub struct Browser;

#[async_trait]
impl Plugin for Browser {
    fn permissions(&self) -> Vec<ToolPermission> {
        BrowserTool::permissions()
    }

    fn bot_tools(&self) -> &'static [(&'static str, &'static str)] {
        &[(NAME, "a web browser to open pages, click, type and take screenshots")]
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        let read_timeout = Duration::from_secs(starting.context.settings.turn_timeout);
        let browser = RemoteBrowser::connect(from_env("TANUKI_BROWSER_")?, read_timeout).await;

        starting.supply(Arc::new(browser));
        Ok(())
    }

    async fn turn(&self, scope: &Scope, context: &ToolContext) -> Result<PluginTurn> {
        if !context.bot.tools.iter().any(|tool| tool == NAME) {
            return Ok(PluginTurn::default());
        }

        let (db, bot_id, session_id) = (scope.db().clone(), context.bot.id, context.session_id.clone());
        let browser = scope.get::<RemoteBrowser>().await?;
        let instructions = PROMPTS.render("browser.md.j2", json!({ "facts": browser.facts() }))?;
        let browser_id = queries::find_browser_id(&db, &session_id, bot_id).await?;
        let tab = Arc::new(Mutex::new(BrowserTab::new(browser, browser_id)));
        let tool = BrowserTool::new(tab.clone());

        let release = async move {
            let mut tab = tab.lock().await;
            tab.close().await;

            match tab.browser_id() {
                Some(browser_id) => queries::update_browser_id(&db, &session_id, bot_id, browser_id).await,
                None => Ok(()),
            }
        };

        Ok(PluginTurn::default().tool(Arc::new(tool)).instructions(instructions).on_release(release))
    }
}

#[hooks]
impl Browser {
    #[hook]
    async fn forget_sessions(&self, bot: On<BotDeleted>, db: Db) -> Result {
        queries::delete_browser_sessions(&db, bot.bot_id).await
    }
}
