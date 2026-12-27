use tanuki::hooks::Owner;
use tanuki::prelude::*;
use tanuki::services::Visibility;

use crate::services::status::StatusService;

pub struct VisibilityHooks;

impl Owner for VisibilityHooks {
    fn name(&self) -> &str {
        "visibility"
    }
}

#[hooks]
impl VisibilityHooks {
    #[hook]
    async fn narrow_conversations(
        &self,
        narrowed: On<dyn VisibilityNarrowed>,
        visibility: Dep<dyn Visibility>,
        statuses: Dep<StatusService>,
    ) -> Result {
        visibility.narrow(&narrowed).await?;
        statuses.forget_public(&narrowed.conversation_prefix()).await
    }
}
