use tanuki::hooks::Owner;
use tanuki::prelude::*;
use tanuki::services::Bots;

pub struct BotHooks;

impl Owner for BotHooks {
    fn name(&self) -> &str {
        "bots"
    }
}

#[hooks]
impl BotHooks {
    #[hook(partition = |_| "bots:builtins".to_owned())]
    async fn sync_builtins(&self, _started: On<TanukiStarted>, bots: Dep<dyn Bots>) -> Result {
        bots.sync_builtins().await
    }

    #[hook(partition = |_| "bots:builtins".to_owned())]
    async fn follow_default_model(&self, _changed: On<ModelsChanged>, bots: Dep<dyn Bots>) -> Result {
        bots.sync_builtins().await
    }
}
