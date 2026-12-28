use std::any::{Any, TypeId};

use tanuki::hooks::{DeclaredBy, Hook};
use tanuki::plugin::{channels, replies};
use tanuki::prelude::*;
use tanuki::protocol::{HookAnswer, HookCall};
use tanuki::schema::JsonObject;

use crate::hosted::access::Grant;
use crate::hosted::definition::HookDefinition;
use crate::hosted::events::{About, describe};
use crate::hosted::host::WORK_LIMIT;
use crate::hosted::plugin::HostedPlugin;

tanuki::inventory::submit! {
    DeclaredBy { owner: TypeId::of::<HostedPlugin>, hooks: declare }
}

fn declare(owner: Arc<dyn Any + Send + Sync>) -> Vec<Hook> {
    let Ok(plugin) = owner.downcast::<HostedPlugin>() else {
        return Vec::new();
    };
    let mut hooks: Vec<_> = plugin.definition.hooks.iter().map(|hook| plugin.hook(hook)).collect();

    if plugin.definition.chat().is_some() {
        hooks.extend(replies::hooks(plugin.clone()));
    }

    if plugin.definition.channels().is_some() {
        hooks.extend(channels::hooks(plugin));
    }

    hooks
}

impl HostedPlugin {
    fn hook(&self, declared: &'static HookDefinition) -> Hook {
        let manifest = &declared.manifest;
        let plugin = self.clone();
        let run = move |event: Occurrence, scope: Scope| {
            let plugin = plugin.clone();
            async move { plugin.run_hook(declared, event, scope).await }
        };
        let mut hook = Hook::on_event(self.label(), &manifest.name, manifest.event.clone(), run);
        hook.external_write = manifest.external_write;
        hook.silent_failure = manifest.silent_failure;
        let hook = if manifest.when.is_empty() {
            hook
        } else {
            hook.only_when(|event| event.payload().is_ok_and(|payload| declared.wants(&payload)))
        };

        match &declared.partition {
            Some(partition) => hook.partitioned_by(|event| partition.fill(&payload_of(event))),
            None => hook,
        }
    }

    async fn run_hook(&self, declared: &HookDefinition, event: Occurrence, scope: Scope) -> Result {
        let context: HookContext = scope.build().await?;
        let name = &declared.manifest.name;
        let grant = Grant { cause: Some(event.id()), ..Grant::default() };
        let call = HookCall {
            hook: name.clone(),
            event: describe(&event)?,
            operation_id: operation_id(event.id(), &format!("{}.{name}", self.label())),
            attempt: context.attempt,
            final_attempt: context.final_attempt,
            core: self.program.core(WORK_LIMIT, grant)?,
        };

        scope.db().release().await?;
        let HookAnswer { events } = self.program.require("hook", &call, WORK_LIMIT).await?;
        self.record(scope.events(), events, About::default()).await
    }
}

pub fn operation_id(event_id: Uuid, step: &str) -> Uuid {
    Uuid::new_v5(&event_id, step.as_bytes())
}

fn payload_of(event: &Occurrence) -> JsonObject {
    event.payload().unwrap_or_default()
}
