use tanuki::prelude::*;
use tanuki::schema::subscription::SubscriptionTypeListItem;
use tanuki::services::Identities;

use crate::code::Runners;
use crate::events::WorkflowReviewRequested;
use crate::schema::{TriggerOption, WorkflowActionOption, WorkflowCapabilities};
use crate::triggers;

#[derive(Service)]
pub struct Capabilities {
    context: Dep<Context>,
    identities: Dep<dyn Identities>,
    runners: Dep<Runners>,
}

impl Capabilities {
    pub fn offered(&self, user: &User) -> WorkflowCapabilities {
        let registry = &self.context.registry;
        let conversations = registry.subscribable_types().into_iter().filter_map(|item| self.converse(item));
        let signals = registry.kinds().filter_map(|kind| self.signal(user, kind));
        let workflow_code = registry
            .sandbox()
            .filter(|_| self.identities.is_admin(user) && !self.runners.is_empty())
            .and_then(|sandbox| sandbox.workflow_code());
        let actions = || {
            let plugins = registry.plugins().iter();
            plugins.filter_map(|plugin| Some((plugin.name().to_owned(), plugin.workflow_action()?)))
        };

        WorkflowCapabilities {
            runners: workflow_code.map(|_| self.runners.options()).unwrap_or_default(),
            triggers: conversations.chain(signals).collect(),
            workflow_code,
            maintenance: registry.handled(WorkflowReviewRequested::NAME),
            destinations: actions().map(|(name, action)| (name, action.target_hint().to_owned())).collect(),
            actions: actions()
                .map(|(name, action)| {
                    let option = WorkflowActionOption {
                        label: action.action_label().map(str::to_owned),
                        title_label: action.title_label().map(str::to_owned),
                        requires_connection: registry.integration(&name).is_some(),
                        returns_result: action.receipt().is_some(),
                    };
                    (name, option)
                })
                .collect(),
        }
    }

    pub fn signal(&self, user: &User, kind: &Kind) -> Option<TriggerOption> {
        triggers::option(&self.context.registry, kind, self.identities.is_admin(user))
    }

    fn converse(&self, item: SubscriptionTypeListItem) -> Option<TriggerOption> {
        let registry = &self.context.registry;
        let observer = registry.observer(&item.event_type)?;
        let channel = registry.find(&item.plugin)?.reply_channel();

        Some(TriggerOption {
            requires_connection: registry.integration(&item.plugin).is_some(),
            event_type: item.event_type,
            plugin: item.plugin,
            fields: item.fields,
            scope: None,
            boolean_fields: Vec::new(),
            reply: channel.is_some(),
            reply_result: channel.is_some_and(|channel| channel.receipt().is_some()),
            external_delivery: observer.supports_external_delivery(),
        })
    }
}
