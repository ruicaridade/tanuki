use tanuki::prelude::*;
use tanuki::schema::bot::{BotDetail, BotProfilePatch};
use tanuki::services::Bots;

#[derive(Service)]
pub struct ProfileTool {
    bots: Dep<dyn Bots>,
}

#[tools(external_write = false)]
impl ProfileTool {
    #[tool(
        "Change your own display name, handle, description or config when someone asks you to. \
        Omit fields that stay the same; a config you send replaces the whole config.",
        level = Edit
    )]
    async fn update_profile(&self, context: &ToolContext, profile: BotProfilePatch) -> Result<BotDetail> {
        let updated = self.bots.update_profile(&context.bot, profile, context.speaker_user_id()).await?;
        Ok(updated.detail())
    }
}
