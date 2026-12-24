use std::collections::HashSet;

use serde_json::json;
use tanuki::prelude::*;
use tanuki::services::{Access, Bots};

use crate::prompts::PROMPTS;
use crate::queries::{control as controls, expert as queries};

#[derive(Debug, thiserror::Error, Failure)]
pub enum ExpertError {
    #[error("There is no bot '{name}' that this bot could hand work to")]
    #[failure(status = NOT_FOUND, name = "ExpertNotFoundError")]
    NotFound { name: String },
}

#[schema]
pub struct ExpertUpdate {
    #[garde(length(max = 50))]
    pub bots: Vec<String>,
}

#[schema]
pub struct ExpertListItem {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub chosen: bool,
}

#[derive(Service)]
pub struct ExpertService {
    events: EventSink,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
}

impl ExpertService {
    pub async fn list_choices(&self, bot: &Bot, user: &User) -> Result<Vec<ExpertListItem>> {
        let chosen = self.chosen(bot).await?;
        let item = |choice: Bot| ExpertListItem {
            chosen: chosen.contains(&choice.id),
            name: choice.name,
            display_name: choice.display_name,
            description: choice.description,
        };
        Ok(self.choices(bot, Some(user.id)).await?.into_iter().map(item).collect())
    }

    pub async fn choose(&self, bot: &Bot, user: &User, names: &[String]) -> Result<Vec<ExpertListItem>> {
        let db = self.events.db();
        controls::get_control_for_update(db, bot.id).await?;

        let choices = self.choices(bot, Some(user.id)).await?;
        let mut expert_ids = Vec::new();

        for name in names {
            let choice = choices.iter().find(|choice| choice.name == *name);
            expert_ids.push(choice.ok_or_else(|| ExpertError::NotFound { name: name.clone() })?.id);
        }

        let visible: Vec<_> = choices.iter().map(|choice| choice.id).collect();
        queries::delete_experts(db, bot.id, &visible).await?;
        queries::create_experts(db, bot.id, &expert_ids).await?;
        self.events.emit(BotExpertsUpdated { bot_id: bot.id, user_id: user.id, expert_ids }).await?;

        self.list_choices(bot, user).await
    }

    pub async fn list_reachable(&self, bot: &Bot, participants: &[Option<Uuid>]) -> Result<Vec<Bot>> {
        let chosen = self.chosen(bot).await?;

        if chosen.is_empty() || participants.is_empty() {
            return Ok(Vec::new());
        }

        let mut reachable = self.bots.list().await?;
        reachable.retain(|expert| chosen.contains(&expert.id));

        for user_id in participants {
            reachable = self.access.accessible(reachable, *user_id).await?;
        }

        Ok(reachable)
    }

    pub async fn introduce(&self, context: &ToolContext) -> Result<Option<String>> {
        let experts = self.list_reachable(&context.bot, &context.participants.all()).await?;

        if experts.is_empty() {
            return Ok(None);
        }

        let described: Vec<_> = experts
            .iter()
            .map(|expert| {
                json!({
                    "name": expert.name,
                    "display_name": expert.display_name,
                    "description": expert.description,
                })
            })
            .collect();
        PROMPTS.render("experts.md.j2", json!({ "experts": described })).map(Some)
    }

    async fn chosen(&self, bot: &Bot) -> Result<HashSet<Uuid>> {
        Ok(queries::list_expert_ids(self.events.db(), bot.id).await?.into_iter().collect())
    }

    async fn choices(&self, bot: &Bot, user_id: Option<Uuid>) -> Result<Vec<Bot>> {
        let mut choices = self.access.accessible(self.bots.list().await?, user_id).await?;
        choices.retain(|choice| choice.id != bot.id);
        Ok(choices)
    }
}
