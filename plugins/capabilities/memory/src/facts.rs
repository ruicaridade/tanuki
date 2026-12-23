use tanuki::prelude::*;
use tanuki::services::Visibility;

use crate::errors::MemoryError;
use crate::models::Fact;
use crate::queries::{self, FactCreation};
use crate::schema::{FactCreate, FactDetail, FactSearch, Speaker};
use crate::service::{find_asker, find_request, visible_actors};

const LIMIT: i64 = 100;

#[derive(Service)]
pub struct FactService {
    db: Db,
    visibility: Dep<dyn Visibility>,
}

impl FactService {
    pub async fn search(&self, context: &ToolContext, search: FactSearch) -> Result<Vec<FactDetail>> {
        let (bot_id, person, actors) = (context.bot.id, find_person(context)?, visible_actors(context));
        let words = search.query.as_deref();
        let found = queries::list_facts(&self.db, bot_id, person, &actors, words).await?;
        Ok(found.into_iter().map(Fact::detail).collect())
    }

    pub async fn knows(&self, context: &ToolContext) -> Result<bool> {
        let Ok(person) = find_person(context) else {
            return Ok(false);
        };

        let actors = visible_actors(context);
        Ok(queries::count_facts(&self.db, context.bot.id, person, &actors).await? > 0)
    }

    pub async fn save(&self, context: &ToolContext, fact: FactCreate) -> Result<FactDetail> {
        let (bot_id, person, actors) = (context.bot.id, find_person(context)?, visible_actors(context));

        if queries::count_facts(&self.db, bot_id, person, &actors).await? >= LIMIT {
            return Err(MemoryError::TooManyFacts { limit: LIMIT }.into());
        }

        let request = find_request(context);
        let conversation_key = request.as_ref().map(|request| &*request.turn.conversation_key);
        let actor = match conversation_key {
            Some(key) => self.visibility.settle_actor(key, &context.memory_actor_id).await?,
            None => context.memory_actor_id.clone(),
        };
        let creation = FactCreation {
            bot_id,
            user_id: person,
            memory_actor_id: &actor,
            conversation_key,
            text: &fact.text,
        };
        Ok(queries::create_fact(&self.db, creation).await?.detail())
    }

    pub async fn forget(&self, context: &ToolContext, fact_id: Uuid) -> Result<FactDetail> {
        let (bot_id, person, actors) = (context.bot.id, find_person(context)?, visible_actors(context));
        let forgotten = queries::delete_fact(&self.db, bot_id, person, &actors, fact_id).await?;
        Ok(forgotten.ok_or(MemoryError::FactNotFound { id: fact_id })?.detail())
    }
}

fn find_person(context: &ToolContext) -> Result<Uuid, MemoryError> {
    let person = context.speaker_user_id().filter(|_| matches!(find_asker(context), Some(Speaker::Person)));
    person.ok_or(MemoryError::PersonUnknown)
}
