use tanuki::avatars;
use tanuki::prelude::*;
use tanuki::schema::bot::{BotCreate, BotPatch, BotProfilePatch, BotToolName};
use tanuki::services::{Access, Bots, Identities, Models};

use crate::builtins::{BUILTIN_BOTS, BuiltinBot};
use crate::queries::bot::{self as queries, BotDefinition};
use crate::queries::{team as teams, user as users};
use crate::services::quoted;

#[derive(Debug, thiserror::Error, Failure)]
pub enum BotError {
    #[error("no bot is named '{name}', or the person asking has no access to it")]
    #[failure(status = NOT_FOUND, name = "BotNotFoundError")]
    NotFound { name: String },
    #[error("a bot named '{name}' already exists")]
    #[failure(status = CONFLICT, name = "BotExistsError")]
    Exists { name: String },
    #[error("the name '{name}' is kept for an MCP client; choose another or ask a Tanuki admin")]
    #[failure(status = FORBIDDEN, name = "BotNameReservedError")]
    Reserved { name: String },
    #[error("nobody may own more than {limit} bots they made; delete one first, or ask a Tanuki admin")]
    #[failure(status = CONFLICT, name = "BotLimitError")]
    TooMany { limit: u32 },
    #[error("bot '{name}' is built in and can't be changed or deleted")]
    #[failure(status = FORBIDDEN, name = "BuiltinBotError")]
    Builtin { name: String },
    #[error("'{name}' isn't one of the tools bots can use; list the tools first")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "BotToolError")]
    Tool { name: String },
    #[error("'{name}' is on the teams {teams}; take it off them first")]
    #[failure(status = CONFLICT, name = "BotOnTeamsError")]
    OnTeams { name: String, teams: String },
    #[error("'{name}' leads the teams {teams}; give them another leader or delete them first")]
    #[failure(status = CONFLICT, name = "BotLeadsTeamsError")]
    LeadsTeams { name: String, teams: String },
    #[error("{model} has no thinking level '{level}'; use one of {levels}")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "BotThinkingError")]
    Thinking { model: String, level: ThinkingLevel, levels: String },
}

pub fn require_custom(bot: &Bot) -> Result {
    if bot.builtin {
        return Err(BotError::Builtin { name: bot.name.clone() }.into());
    }

    Ok(())
}

#[derive(Service)]
#[service(dyn Bots)]
pub struct BotService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
    access: Dep<dyn Access>,
    identities: Dep<dyn Identities>,
    models: Dep<dyn Models>,
}

#[async_trait]
impl Bots for BotService {
    async fn sync_builtins(&self) -> Result {
        for builtin in &BUILTIN_BOTS {
            self.sync_builtin(builtin).await?;
        }

        Ok(())
    }

    async fn list(&self) -> Result<Vec<Bot>> {
        queries::list_bots(&self.db).await
    }

    async fn get(&self, name: &str) -> Result<Bot> {
        let found = queries::find_bot(&self.db, name).await?;
        Ok(found.ok_or_else(|| BotError::NotFound { name: name.to_owned() })?)
    }

    async fn find(&self, bot_id: Uuid) -> Result<Option<Bot>> {
        queries::find_bot_by_id(&self.db, bot_id).await
    }

    async fn create(&self, draft: BotCreate, owner_id: Uuid) -> Result<Bot> {
        let admin = self.is_admin(Some(owner_id)).await?;
        self.require_free_name(&draft.name, admin).await?;

        if !admin {
            self.require_room(owner_id).await?;
        }

        let model_id = draft.model_id.map(String::from);
        self.require_model(model_id.as_deref(), draft.config.thinking.as_ref()).await?;
        self.require_tools(&draft.tools)?;

        let name = draft.name.into_inner();
        let definition = BotDefinition {
            display_name: draft.display_name.map_or_else(|| default_display_name(&name), String::from),
            description: draft.description.into_inner(),
            soul: draft.soul.into_inner(),
            model_id,
            tools: draft.tools.into_iter().map(String::from).collect(),
            config: draft.config,
            avatar: draft.avatar.unwrap_or_else(|| avatars::default_for(&name)),
            can_join_teams: draft.can_join_teams,
            name,
        };
        let bot = self.save_new(&definition, Some(owner_id)).await?;
        self.access.grant_owner(&bot, owner_id).await?;
        Ok(bot)
    }

    async fn update(&self, bot: &Bot, changes: BotPatch, updated_by: Option<Uuid>) -> Result<Bot> {
        require_custom(bot)?;

        if let Some(name) = changes.name.as_deref().filter(|name| *name != bot.name) {
            self.require_free_name(name, self.is_admin(updated_by).await?).await?;
        }

        let model_id = match changes.model_id {
            Some(model_id) => model_id.map(String::from),
            None => bot.model_id.clone(),
        };
        let thinking = changes.config.as_ref().and_then(|config| config.thinking.as_ref());
        let thinking = thinking.filter(|level| bot.config.thinking.as_ref() != Some(level));

        if model_id != bot.model_id || thinking.is_some() {
            self.require_model(model_id.as_deref(), thinking).await?;
        }

        if let Some(tools) = &changes.tools {
            self.require_tools(tools)?;
        }

        if changes.can_join_teams == Some(false) {
            self.require_teamless(bot).await?;
        }

        let held = definition(bot);
        let definition = BotDefinition {
            name: changes.name.map_or(held.name, String::from),
            display_name: changes.display_name.map_or(held.display_name, String::from),
            description: changes.description.map_or(held.description, String::from),
            soul: changes.soul.map_or(held.soul, String::from),
            model_id,
            tools: changes.tools.map_or(held.tools, |tools| tools.into_iter().map(String::from).collect()),
            config: changes.config.unwrap_or(held.config),
            avatar: changes.avatar.unwrap_or(held.avatar),
            can_join_teams: changes.can_join_teams.unwrap_or(held.can_join_teams),
        };
        self.save(bot, &definition).await
    }

    async fn update_profile(
        &self,
        bot: &Bot,
        profile: BotProfilePatch,
        updated_by: Option<Uuid>,
    ) -> Result<Bot> {
        self.update(bot, profile.into(), updated_by).await
    }

    async fn delete(&self, bot: &Bot) -> Result {
        require_custom(bot)?;
        self.require_no_leadership(bot).await?;
        queries::delete_bot(&self.db, bot.id).await?;
        self.events.emit(BotDeleted { bot_id: bot.id, name: bot.name.clone() }).await?;
        Ok(())
    }
}

impl BotService {
    async fn sync_builtin(&self, builtin: &BuiltinBot) -> Result {
        let definition = builtin.definition();

        match queries::find_bot(&self.db, builtin.name).await? {
            None => self.save_new(&definition, None).await.map(drop),
            Some(bot) if self::definition(&bot) == definition => Ok(()),
            Some(bot) => self.save(&bot, &definition).await.map(drop),
        }
    }

    async fn save_new(&self, definition: &BotDefinition, created_by: Option<Uuid>) -> Result<Bot> {
        let bot = queries::create_bot(&self.db, definition, created_by).await?;
        self.events.emit(BotCreated { bot_id: bot.id, name: bot.name.clone() }).await?;
        self.announce_avatar(&bot).await?;
        Ok(bot)
    }

    async fn save(&self, bot: &Bot, definition: &BotDefinition) -> Result<Bot> {
        let updated = queries::update_bot(&self.db, bot.id, definition).await?;
        self.events.emit(BotUpdated { bot_id: updated.id, name: updated.name.clone() }).await?;

        if updated.avatar != bot.avatar {
            self.announce_avatar(&updated).await?;
        }

        Ok(updated)
    }

    async fn announce_avatar(&self, bot: &Bot) -> Result {
        let changed =
            BotAvatarChanged { bot_id: bot.id, name: bot.name.clone(), avatar: bot.avatar.0.clone() };
        self.events.emit(changed).await?;
        Ok(())
    }

    async fn is_admin(&self, user_id: Option<Uuid>) -> Result<bool> {
        let Some(user_id) = user_id else {
            return Ok(false);
        };

        let user = users::find_user(&self.db, user_id).await?;
        Ok(user.is_some_and(|user| self.identities.is_admin(&user)))
    }

    async fn require_model(&self, model_id: Option<&str>, thinking: Option<&ThinkingLevel>) -> Result {
        let models = self.models.catalog().await?;
        let model = match model_id {
            Some(model_id) => Some(models.get(model_id)?),
            None => models.default_model_id().and_then(|model_id| models.find(model_id)),
        };

        let (Some(model), Some(level)) = (model, thinking) else {
            return Ok(());
        };

        if model.choice.thinking.contains(level) {
            return Ok(());
        }

        let levels: Vec<_> = model.choice.thinking.iter().map(ThinkingLevel::as_str).collect();
        let (model, levels) = (model.choice.name.clone(), quoted(&levels));
        Err(BotError::Thinking { model, level: level.clone(), levels }.into())
    }

    async fn require_free_name(&self, name: &str, admin: bool) -> Result {
        if BuiltinBot::named(name).is_some() || queries::exists_bot(&self.db, name).await? {
            return Err(BotError::Exists { name: name.to_owned() }.into());
        }

        if !admin && self.context.settings.mcp_grants.iter().any(|grant| grant.bot.as_str() == name) {
            return Err(BotError::Reserved { name: name.to_owned() }.into());
        }

        Ok(())
    }

    async fn require_room(&self, user_id: Uuid) -> Result {
        users::get_user_for_update(&self.db, user_id).await?;

        let limit = self.context.settings.bots_per_person;
        let made = queries::count_created_bots(&self.db, user_id).await?;

        if made >= limit.into() {
            return Err(BotError::TooMany { limit }.into());
        }

        Ok(())
    }

    async fn require_teamless(&self, bot: &Bot) -> Result {
        queries::exists_bot_for_update(&self.db, bot.id).await?;

        let teams = teams::list_team_names(&self.db, bot.id).await?;

        if !teams.is_empty() {
            return Err(BotError::OnTeams { name: bot.name.clone(), teams: quoted(&teams) }.into());
        }

        Ok(())
    }

    async fn require_no_leadership(&self, bot: &Bot) -> Result {
        queries::exists_bot_for_update(&self.db, bot.id).await?;

        let led = teams::list_led_teams(&self.db, bot.id).await?;

        if !led.is_empty() {
            let names: Vec<_> = led.into_iter().map(|team| team.name).collect();
            return Err(BotError::LeadsTeams { name: bot.name.clone(), teams: quoted(&names) }.into());
        }

        Ok(())
    }

    fn require_tools(&self, tools: &[BotToolName]) -> Result {
        let offered = self.context.registry.bot_tools();

        match tools.iter().find(|tool| !offered.contains_key(tool.as_str())) {
            Some(unknown) => Err(BotError::Tool { name: unknown.to_string() }.into()),
            None => Ok(()),
        }
    }
}

fn definition(bot: &Bot) -> BotDefinition {
    BotDefinition {
        name: bot.name.clone(),
        display_name: bot.display_name.clone(),
        description: bot.description.clone(),
        soul: bot.soul.clone(),
        model_id: bot.model_id.clone(),
        tools: bot.tools.0.clone(),
        config: bot.config.0.clone(),
        avatar: bot.avatar.0.clone(),
        can_join_teams: bot.can_join_teams,
    }
}

fn default_display_name(name: &str) -> String {
    let mut starts_word = true;

    name.chars()
        .map(|letter| {
            let shown = match letter {
                '_' => ' ',
                _ if starts_word => letter.to_ascii_uppercase(),
                _ => letter,
            };
            starts_word = !letter.is_ascii_lowercase();
            shown
        })
        .collect()
}
