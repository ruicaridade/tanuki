use async_trait::async_trait;

use crate::error::Result;
use crate::event::{Kind, Occurrence};
use crate::models::Bot;
use crate::schema::workflow::WorkflowInvocation;
use crate::scope::Scope;

pub trait ActionInfo: Send + Sync {
    fn action_label(&self) -> Option<&'static str> {
        None
    }

    fn title_label(&self) -> Option<&'static str> {
        None
    }

    fn target_hint(&self) -> &'static str;

    fn receipt(&self) -> Option<&'static Kind> {
        None
    }
}

#[async_trait]
pub trait WorkflowAction: ActionInfo {
    async fn accepts_target(&self, scope: &Scope, bot: &Bot, target: &str, title: &str) -> Result<bool>;

    async fn plan_action(
        &self,
        scope: &Scope,
        bot: &Bot,
        target: &str,
        invocation: &WorkflowInvocation,
        source: Option<&Occurrence>,
    ) -> Result<Option<Occurrence>>;
}

#[macro_export]
macro_rules! __deliver_through_channels {
    ($plugin:ty) => {
        #[$crate::async_trait]
        impl $crate::plugin::WorkflowAction for $plugin {
            async fn accepts_target(
                &self,
                scope: &$crate::scope::Scope,
                bot: &$crate::models::Bot,
                target: &str,
                _title: &str,
            ) -> $crate::Result<bool> {
                let planned =
                    $crate::plugin::channels::plan(self, scope, bot, target, "Validate destination", None);
                Ok(planned.await?.is_some())
            }

            async fn plan_action(
                &self,
                scope: &$crate::scope::Scope,
                bot: &$crate::models::Bot,
                target: &str,
                invocation: &$crate::schema::workflow::WorkflowInvocation,
                source: Option<&$crate::event::Occurrence>,
            ) -> $crate::Result<Option<$crate::event::Occurrence>> {
                let text = invocation.text(false)?;
                $crate::plugin::channels::plan(self, scope, bot, target, &text, source).await
            }
        }
    };
}

#[macro_export]
macro_rules! __deliver_through_integration {
    ($plugin:ty) => {
        #[$crate::async_trait]
        impl $crate::plugin::WorkflowAction for $plugin {
            async fn accepts_target(
                &self,
                scope: &$crate::scope::Scope,
                bot: &$crate::models::Bot,
                target: &str,
                title: &str,
            ) -> $crate::Result<bool> {
                let delivery = $crate::schema::workflow::WorkflowDelivery {
                    target: target.to_owned(),
                    text: "Preview".to_owned(),
                    title: title.to_owned(),
                    source_id: None,
                };
                Ok($crate::plugin::integration::plan(self, scope, bot, delivery).await?.is_some())
            }

            async fn plan_action(
                &self,
                scope: &$crate::scope::Scope,
                bot: &$crate::models::Bot,
                target: &str,
                invocation: &$crate::schema::workflow::WorkflowInvocation,
                source: Option<&$crate::event::Occurrence>,
            ) -> $crate::Result<Option<$crate::event::Occurrence>> {
                let delivery = $crate::schema::workflow::WorkflowDelivery {
                    target: target.to_owned(),
                    text: invocation.text(false)?,
                    title: invocation.title.clone(),
                    source_id: source.map($crate::event::Occurrence::id),
                };
                $crate::plugin::integration::plan(self, scope, bot, delivery).await
            }
        }
    };
}

pub use __deliver_through_channels as deliver_through_channels;
pub use __deliver_through_integration as deliver_through_integration;
