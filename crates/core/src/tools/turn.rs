use std::collections::HashMap;
use std::sync::Arc;

use futures::future::BoxFuture;
use tanuki::Result;
use tanuki::context::Context;
use tanuki::plugin::{Plugin, PluginTurn};
use tanuki::protocol::HarnessMessage;
use tanuki::queries::control as controls;
use tanuki::schema::connection::UnsealedConnection;
use tanuki::schema::control::ControlUpdate;
use tanuki::scope::{Dep, Scope, Service};
use tanuki::services::Access;
use tanuki::skills::SkillLibrary;
use tanuki::tool::ToolContext;
use tanuki::tracing::warn;
use tanuki::turn::{Finish, Prepare};

use crate::mcp::{ToolLimit, ToolOffer, Toolbox};
use crate::services::message::MessageService;
use crate::tools;
use crate::tools::message::MessageTool;

#[derive(Default)]
struct Releases(Vec<BoxFuture<'static, Result>>);

#[derive(Service)]
pub struct TurnTools {
    scope: Scope,
    context: Dep<Context>,
    access: Dep<dyn Access>,
    messages: Dep<MessageService>,
}

#[derive(Default)]
pub struct OpenedPlugins {
    pub instructions: Vec<String>,
    pub skills: Vec<SkillLibrary>,
    pub prepare: Vec<Prepare>,
    finishes: Vec<Finish>,
    releases: Releases,
}

impl TurnTools {
    pub fn empty(&self, context: ToolContext) -> Toolbox {
        Toolbox::new(context, self.access.clone(), ControlUpdate::default(), None)
    }

    pub async fn open(
        &self,
        context: ToolContext,
        connected: HashMap<String, UnsealedConnection>,
        limit: Option<ToolLimit>,
    ) -> Result<(Toolbox, OpenedPlugins)> {
        let control = controls::find_control(self.scope.db(), context.bot.id).await?;
        let policy = control.map(|control| control.policy()).unwrap_or_default();
        let mut toolbox = Toolbox::new(context, self.access.clone(), policy, limit);
        let mut opened = OpenedPlugins::default();

        match self.fill(&mut toolbox, &mut opened, connected).await {
            Ok(()) => Ok((toolbox, opened)),
            Err(error) => {
                opened.release().await;
                Err(error)
            }
        }
    }

    async fn fill(
        &self,
        toolbox: &mut Toolbox,
        opened: &mut OpenedPlugins,
        mut connected: HashMap<String, UnsealedConnection>,
    ) -> Result {
        toolbox.add_core(tools::core(&self.scope, &toolbox.context().bot).await?)?;

        if self.messages.is_offered(toolbox.context()).await? {
            toolbox.add_core(vec![self.scope.get::<MessageTool>().await?.into_inner()])?;
        }

        for plugin in self.context.registry.plugins() {
            let connection = connected.remove(plugin.name());
            let binding = connection.as_ref().map(|connection| connection.binding.clone());
            let Some(turn) = self.enter(&**plugin, toolbox.context(), connection).await? else {
                continue;
            };

            let offer = opened.keep(turn);
            opened
                .skills
                .extend(self.context.skills.connected.get(plugin.name()).into_iter().flatten().cloned());
            toolbox.add_plugin(&**plugin, offer, binding).await?;
        }

        Ok(())
    }

    async fn enter(
        &self,
        plugin: &dyn Plugin,
        context: &ToolContext,
        connection: Option<UnsealedConnection>,
    ) -> Result<Option<PluginTurn>> {
        match (plugin.integration(), connection) {
            (None, _) => plugin.turn(&self.scope, context).await.map(Some),
            (Some(integration), Some(connection)) => {
                integration.connect(&self.scope, context, connection).await.map(Some)
            }
            (Some(_), None) => Ok(None),
        }
    }
}

impl OpenedPlugins {
    fn keep(&mut self, turn: PluginTurn) -> ToolOffer {
        self.instructions.extend(turn.instructions);
        self.skills.extend(turn.skills);
        self.prepare.extend(turn.prepare);
        self.finishes.extend(turn.finish);
        self.releases.0.extend(turn.release);

        ToolOffer { tools: turn.tools, servers: turn.servers, requirements: turn.requirements }
    }

    pub async fn finish(&mut self, messages: Arc<[HarnessMessage]>) -> Result {
        for finish in self.finishes.drain(..) {
            finish(messages.clone()).await?;
        }

        Ok(())
    }

    pub async fn release(&mut self) {
        self.releases.run().await;
    }
}

impl Releases {
    async fn run(&mut self) {
        while let Some(release) = self.0.pop() {
            if let Err(error) = release.await {
                warn!(?error, "a plugin couldn't release its part of a turn");
            }
        }
    }
}

impl Drop for Releases {
    fn drop(&mut self) {
        if self.0.is_empty() {
            return;
        }

        let mut left = Self(std::mem::take(&mut self.0));
        tokio::spawn(async move { left.run().await });
    }
}
