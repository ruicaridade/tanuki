use std::cmp::Reverse;
use std::collections::HashMap;

use chrono::{DateTime, Utc};
use tanuki::clock::utc_now;
use tanuki::memory::{PUBLIC_MEMORY_ACTOR, private_memory_actor};
use tanuki::prelude::*;
use tanuki::services::{Access, Bots, Visibility};
use tanuki::text;

use crate::queries::status as queries;
use crate::queries::status::BotStatus;
use crate::services::bot_message::API_MEMORY;

text!(pub StatusText(1..=140, trim));

#[schema]
pub struct StatusUpdate {
    #[schemars(
        description = "One short line in plain words, such as: Comparing three venues for the launch"
    )]
    pub text: StatusText,
}

#[schema]
pub struct StatusDetail {
    pub text: String,
}

#[schema]
pub struct StatusListItem {
    pub bot: String,
    pub text: String,
    #[schemars(description = "Whether it comes from a private conversation, so only you can see it")]
    pub private: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Service)]
pub struct StatusService {
    db: Db,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    visibility: Dep<dyn Visibility>,
}

impl StatusService {
    pub async fn change(&self, context: &ToolContext, update: StatusUpdate) -> Result<StatusDetail> {
        let request = context.request();
        let conversation_key = request.map(|request| request.turn.conversation_key.clone());
        let conversation_key = conversation_key.unwrap_or_default();
        let memory_actor_id =
            self.visibility.settle_actor(&conversation_key, &context.memory_actor_id).await?;
        let status = BotStatus {
            bot_id: context.bot.id,
            memory_actor_id,
            conversation_key,
            text: update.text.into(),
            updated_at: utc_now(),
        };

        queries::update_status(&self.db, &status).await?;
        context.events.emit(BotStatusChanged { bot_id: status.bot_id }).await?;
        Ok(StatusDetail { text: status.text })
    }

    pub async fn list(&self, user: &User) -> Result<Vec<StatusListItem>> {
        let bots = self.access.accessible(self.bots.list().await?, Some(user.id)).await?;
        let names: HashMap<_, _> = bots.into_iter().map(|bot| (bot.id, bot.name)).collect();
        let bot_ids: Vec<_> = names.keys().copied().collect();
        let actors = [PUBLIC_MEMORY_ACTOR.to_owned(), private_memory_actor(&[API_MEMORY, &user.actor_id()])];
        let mut found = queries::list_latest_statuses(&self.db, &bot_ids, &actors).await?;
        found.sort_by_key(|status| Reverse(status.updated_at));

        let described = found.into_iter().filter_map(|status| {
            Some(StatusListItem {
                bot: names.get(&status.bot_id)?.clone(),
                text: status.text,
                private: status.memory_actor_id != PUBLIC_MEMORY_ACTOR,
                updated_at: status.updated_at,
            })
        });
        Ok(described.collect())
    }

    pub async fn forget_public(&self, conversation_prefix: &str) -> Result {
        queries::delete_statuses(&self.db, PUBLIC_MEMORY_ACTOR, conversation_prefix).await
    }
}
