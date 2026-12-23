use tanuki::prelude::*;
use tanuki::schema::bot::{BotConfig, BotDetail, BotPatch, BotProfilePatch};
use tanuki::services::Bots;

#[derive(Service)]
pub struct ProfileTool {
    bots: Dep<dyn Bots>,
}

#[tools(external_write = false)]
impl ProfileTool {
    #[tool(
        "Change your own display name, handle, description or avatar when someone asks you to. Omit fields \
        that stay the same.",
        level = Edit
    )]
    async fn update_profile(&self, context: &ToolContext, profile: BotProfilePatch) -> Result<BotDetail> {
        let updated = self.bots.update_profile(&context.bot, profile, context.speaker_user_id()).await?;
        Ok(updated.detail())
    }

    #[tool(
        "Change your own thinking, built-in tools or isolation when someone asks you to. What you send \
        replaces the whole config. A person confirms each call in Tanuki before it happens.",
        level = Edit,
        confirm
    )]
    async fn update_config(&self, context: &ToolContext, config: BotConfig) -> Result<BotDetail> {
        let changes = BotPatch { config: Some(config), ..BotPatch::default() };
        let updated = self.bots.update(&context.bot, changes, context.speaker_user_id()).await?;
        Ok(updated.detail())
    }
}
