use tanuki::hooks::Owner;
use tanuki::prelude::*;
use tanuki::services::Visibility;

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
    ) -> Result {
        visibility.narrow(&narrowed).await
    }
}
