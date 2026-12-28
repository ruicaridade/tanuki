use tanuki::prelude::*;
use tanuki::schema::bot::BotCreate;
use tanuki::schema::template::BotTemplateName;
use tanuki::services::Bots;

use crate::queries::user as users;
use crate::services::bot_skill::BotSkillService;
use crate::services::control::ControlService;
use crate::templates::Templates;

#[derive(Service)]
pub struct TemplateService {
    db: Db,
    bots: Dep<dyn Bots>,
    controls: Dep<ControlService>,
    skills: Dep<BotSkillService>,
    templates: Dep<Templates>,
}

impl TemplateService {
    pub async fn create(&self, template: &BotTemplateName, draft: BotCreate, owner_id: Uuid) -> Result<Bot> {
        let template = self.templates.get(template)?;
        let owner = users::get_user(&self.db, owner_id).await?;
        let bot = self.bots.create(draft, owner_id).await?;

        for (name, files) in &template.skills {
            self.skills.replace_files(&bot, name, files.clone(), Some(owner_id)).await?;
        }

        self.controls.suggest(&bot, &owner, &template.profile.permissions).await?;
        Ok(bot)
    }
}
