use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::prelude::*;
use tanuki::services::Visibility;

use crate::queries::visibility as queries;

#[derive(Service)]
#[service(dyn Visibility)]
pub struct VisibilityService {
    db: Db,
}

impl VisibilityService {
    pub async fn current_actor(&self, conversation_key: &str, memory_actor_id: &str) -> Result<String> {
        if memory_actor_id != PUBLIC_MEMORY_ACTOR {
            return Ok(memory_actor_id.to_owned());
        }

        let narrowed = queries::find_narrowed_actor(&self.db, conversation_key).await?;
        Ok(narrowed.unwrap_or_else(|| memory_actor_id.to_owned()))
    }
}

#[async_trait]
impl Visibility for VisibilityService {
    async fn narrow(&self, narrowed: &On<dyn VisibilityNarrowed>) -> Result {
        let (prefix, actor) = (narrowed.conversation_prefix(), narrowed.memory_actor_id());
        queries::create_narrowing(&self.db, &prefix, &actor).await
    }

    async fn settle_actor(&self, conversation_key: &str, memory_actor_id: &str) -> Result<String> {
        if memory_actor_id == PUBLIC_MEMORY_ACTOR {
            queries::lock_narrowings(&self.db).await?;
        }

        self.current_actor(conversation_key, memory_actor_id).await
    }
}
