use tanuki::error::Unexpected;
use tanuki::prelude::*;
use tanuki::schema::access::{BotBuilderAccess, BotBuilderGrant, BotBuilderRevoke, BotGrantListItem};
use tanuki::schema::bot::{
    BotBuilderCreate, BotBuilderListItem, BotBuilderUpdate, BotCreate, BotDetail, BotModelListItem, BotPatch,
    BotToolListItem,
};
use tanuki::schema::model::ModelId;
use tanuki::schema::template::{BotTemplateDetail, BotTemplateListItem, BotTemplateRead};
use tanuki::services::{Access, Bots, Models};

use crate::services::template::TemplateService;
use crate::templates::Templates;
use crate::tools::require_bot;

const DEFAULT_MODEL: &str = "default";

#[derive(Debug, thiserror::Error, Failure)]
#[error("no person could be identified behind this turn, so nobody would own the bot")]
#[failure(status = FORBIDDEN, name = "BotOwnerMissingError")]
struct OwnerMissing;

#[derive(Service)]
pub struct BotBuilderTool {
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    models: Dep<dyn Models>,
    context: Dep<Context>,
    templates: Dep<Templates>,
    from_template: Dep<TemplateService>,
}

#[tools(opt_in, external_write = false)]
impl BotBuilderTool {
    #[tool("List the templates a new bot can start from, by name, with what each bot does.")]
    async fn list_templates(&self) -> Result<Vec<BotTemplateListItem>> {
        Ok(self.templates.list())
    }

    #[tool("Read one template: its profile, soul, skills and the tool permissions it suggests.")]
    async fn read_template(&self, target: BotTemplateRead) -> Result<BotTemplateDetail> {
        self.templates.get(&target.template)?.detail()
    }

    #[tool(
        "List the bots the person you're talking to can reach, with each one's handle, display name, \
        description, model, tools, config and avatar."
    )]
    async fn list_bots(&self, context: &ToolContext) -> Result<Vec<BotBuilderListItem>> {
        let mut allowed = self.bots.list().await?;

        for user_id in context.participants.all() {
            allowed = self.access.accessible(allowed, user_id).await?;
        }

        let models = self.models.catalog().await?;
        let item = |bot: Bot| BotBuilderListItem {
            model: match &bot.model_id {
                Some(id) => models.find(id).map_or_else(|| id.clone(), |model| model.choice.name.clone()),
                None => DEFAULT_MODEL.to_owned(),
            },
            name: bot.name,
            display_name: bot.display_name,
            description: bot.description,
            tools: bot.tools.0,
            config: bot.config.0,
            avatar: bot.avatar.0,
            can_join_teams: bot.can_join_teams,
        };
        Ok(allowed.into_iter().map(item).collect())
    }

    #[tool(
        "List the models a bot can use, by the name to show people, with what each is for, its thinking \
        levels and the default."
    )]
    async fn list_models(&self) -> Result<Vec<BotModelListItem>> {
        let models = self.models.catalog().await?;
        let listed = models.entries().iter().filter(|entry| entry.offered).map(|entry| BotModelListItem {
            name: entry.choice.name.clone(),
            description: entry.choice.summary.clone(),
            thinking: entry.choice.thinking.clone(),
            default_thinking: entry.choice.default_thinking.clone(),
            default: models.default_model_id() == Some(&entry.model_id),
        });
        Ok(listed.collect())
    }

    #[tool("List the tools a bot can be given, by name, with what each does.")]
    async fn list_tools(&self) -> Result<Vec<BotToolListItem>> {
        let offered = self.context.registry.bot_tools().iter();
        let item = |(name, description): (&&str, &&str)| BotToolListItem {
            name: (*name).to_owned(),
            description: (*description).to_owned(),
        };
        Ok(offered.map(item).collect())
    }

    #[tool(
        "Create a bot on the model the person chose, named exactly as list_models names it. Call it only \
        with the full definition. The person you're talking to becomes its owner, and nobody else can use \
        it until they share it. A person confirms each call in Tanuki before it happens.",
        confirm
    )]
    async fn create_bot(&self, context: &ToolContext, draft: BotBuilderCreate) -> Result<BotDetail> {
        let owner_id = context.initiator_user_id.ok_or(OwnerMissing)?;
        let created = BotCreate {
            name: draft.name,
            display_name: Some(draft.display_name),
            description: draft.description,
            soul: draft.soul,
            model_id: self.model_id(&draft.model).await?,
            tools: draft.tools,
            config: draft.config,
            avatar: Some(draft.avatar),
            can_join_teams: true,
        };

        let bot = match draft.template {
            Some(template) => self.from_template.create(&template, created, owner_id).await?,
            None => self.bots.create(created, owner_id).await?,
        };
        Ok(bot.detail())
    }

    #[tool(
        "Change an existing bot, named in 'bot'. Omit fields that stay the same; a config you send \
        replaces the whole config. A person confirms each call in Tanuki before it happens.",
        confirm
    )]
    async fn update_bot(&self, context: &ToolContext, update: BotBuilderUpdate) -> Result<BotDetail> {
        let bot = self.require(context, &update.bot, BotAccessLevel::Edit).await?;
        let model_id = match &update.model {
            Some(name) => Some(self.model_id(name).await?),
            None => None,
        };
        let changes = BotPatch {
            name: update.name,
            display_name: update.display_name,
            description: update.description,
            soul: update.soul,
            model_id,
            tools: update.tools,
            config: update.config,
            avatar: update.avatar,
            can_join_teams: update.can_join_teams,
        };
        Ok(self.bots.update(&bot, changes, context.speaker_user_id()).await?.detail())
    }

    #[tool("List who can use, change or own a bot, by email, and who gave each of them access.")]
    async fn list_access(
        &self,
        context: &ToolContext,
        target: BotBuilderAccess,
    ) -> Result<Vec<BotGrantListItem>> {
        let bot = self.require(context, &target.bot, BotAccessLevel::Edit).await?;
        self.access.list_grants(&bot).await
    }

    #[tool(
        "Give someone access to a bot, by their work email. Only an owner of that bot can, and the \
        email doesn't have to belong to anyone who has signed in to Tanuki yet. A person confirms each \
        call in Tanuki before it happens.",
        confirm
    )]
    async fn grant_access(
        &self,
        context: &ToolContext,
        request: BotBuilderGrant,
    ) -> Result<Vec<BotGrantListItem>> {
        let bot = self.require(context, &request.bot, BotAccessLevel::Owner).await?;
        self.access.grant(&bot, &request.email, request.level, context.initiator_user_id).await?;
        self.access.list_grants(&bot).await
    }

    #[tool("Take someone's access to a bot away. Only an owner of that bot can.")]
    async fn revoke_access(
        &self,
        context: &ToolContext,
        request: BotBuilderRevoke,
    ) -> Result<Vec<BotGrantListItem>> {
        let bot = self.require(context, &request.bot, BotAccessLevel::Owner).await?;
        self.access.revoke(&bot, &request.email, context.initiator_user_id).await?;
        self.access.list_grants(&bot).await
    }

    async fn require(&self, context: &ToolContext, name: &str, level: BotAccessLevel) -> Result<Bot> {
        require_bot(&*self.bots, &*self.access, context, name, level).await
    }

    async fn model_id(&self, name: &str) -> Result<Option<ModelId>> {
        let models = self.models.catalog().await?;

        match models.named(name) {
            Ok(model_id) => Ok(Some(model_id.parse().map_err(Unexpected::new)?)),
            Err(_) if name == DEFAULT_MODEL => Ok(None),
            Err(unknown) => Err(unknown),
        }
    }
}
