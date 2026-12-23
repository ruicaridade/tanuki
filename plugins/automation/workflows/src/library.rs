use std::collections::HashMap;

use tanuki::prelude::*;
use tanuki::queries::connection as connections;
use tanuki::schema::subscription::SubscriptionDetail;
use tanuki::services::{Access, Bots};

use crate::capabilities::Capabilities;
use crate::models::WorkflowDefinition;
use crate::queries;
use crate::safeguard::WorkflowSafeguard;
use crate::schema::{
    Maintenance, NotificationListItem, RevisionDetail, WorkflowAgentOption, WorkflowAuthoringDetail,
    WorkflowDetail,
};

const PAGE_SIZE: i64 = 40;

#[derive(Service)]
pub struct WorkflowLibrary {
    db: Db,
    context: Dep<Context>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    capabilities: Dep<Capabilities>,
    safeguard: Dep<WorkflowSafeguard>,
}

pub fn describe(
    bot_id: Uuid,
    subscription: SubscriptionDetail,
    definition: Option<&WorkflowDefinition>,
) -> Result<WorkflowDetail> {
    Ok(WorkflowDetail {
        maintenance: Maintenance::Manual,
        maintenance_goal: None,
        revision_id: None,
        verification_pending: false,
        simulation: None,
        draft: definition.is_some_and(|definition| definition.draft.is_some()),
        bot_id,
        subscription,
        layout: definition.map(WorkflowDefinition::layout).transpose()?,
    })
}

impl WorkflowLibrary {
    pub async fn editable(&self, user: &User) -> Result<HashMap<Uuid, Bot>> {
        let visible = self.visible(user).await?.into_iter();
        Ok(visible.filter(|(_, level)| can_edit(*level)).map(|(bot, _)| (bot.id, bot)).collect())
    }

    pub async fn authoring(&self, bot: &Bot, user: &User) -> Result<WorkflowAuthoringDetail> {
        let visible = self.visible(user).await?.into_iter();
        let agents = visible.filter(|(_, level)| can_edit(*level)).map(|(bot, access)| WorkflowAgentOption {
            id: bot.id,
            name: bot.name,
            access,
        });

        Ok(WorkflowAuthoringDetail {
            capabilities: self.capabilities.offered(user),
            primary_bot_id: bot.id,
            agents: agents.collect(),
            connected_plugins: connections::list_bot_plugins(&self.db, bot.id).await?,
        })
    }

    pub async fn workflows(&self, user: &User) -> Result<Vec<WorkflowDetail>> {
        let editable = self.editable(user).await?;
        let bot_ids: Vec<_> = editable.keys().copied().collect();
        let hidden: Vec<_> = self.context.registry.internal_types().into_iter().map(str::to_owned).collect();

        let drafts = queries::list_drafts(&self.db, &bot_ids).await?;
        let live = queries::list_live_subscriptions(&self.db, &bot_ids, &hidden).await?;
        let live_ids: Vec<_> = live.iter().map(|subscription| subscription.id).collect();
        let definitions = queries::list_definitions(&self.db, &live_ids).await?.into_iter();
        let definitions: HashMap<_, _> = definitions.map(|found| (found.subscription_id, found)).collect();

        let drafts = drafts.iter().filter_map(|definition| {
            let subscription = definition.draft.as_ref()?.subscription.clone();
            Some(describe(definition.bot_id, subscription, Some(definition)))
        });
        let live = live.iter().map(|subscription| {
            describe(subscription.bot_id, subscription.detail(), definitions.get(&subscription.id))
        });
        let mut workflows = drafts.chain(live).collect::<Result<Vec<_>>>()?;

        workflows.retain(|workflow| {
            let graph = workflow.layout.as_ref().and_then(|layout| layout.graph.as_ref());
            graph.is_none_or(|graph| graph.bot_ids().all(|bot_id| editable.contains_key(&bot_id)))
        });
        self.add_revisions(user, &mut workflows).await?;

        Ok(workflows)
    }

    pub async fn families(&self, user: &User, workflow_ids: &[Uuid]) -> Result<HashMap<Uuid, Uuid>> {
        let own = workflow_ids.iter().map(|workflow_id| (*workflow_id, *workflow_id));
        let recorded = queries::list_workflow_families(&self.db, user.id, workflow_ids).await?;
        Ok(own.chain(recorded).collect())
    }

    pub async fn revisions(&self, user: &User, workflow_id: Uuid) -> Result<Vec<RevisionDetail>> {
        let latest = queries::find_latest_revision(&self.db, workflow_id).await?;
        let Some(latest) = latest.filter(|latest| latest.user_id == user.id) else {
            return Ok(Vec::new());
        };
        let Some(bot) = self.bots.find(latest.bot_id).await? else {
            return Ok(Vec::new());
        };

        if !self.access.allows(&bot, Some(user.id), BotAccessLevel::Edit).await? {
            return Ok(Vec::new());
        }

        let revisions = queries::list_revisions(&self.db, latest.family_id, bot.id, user.id).await?;
        let details = revisions.iter().map(|revision| {
            Ok(RevisionDetail {
                revision_id: revision.id,
                workflow_id: revision.workflow_id,
                plan: revision.workflow()?,
            })
        });
        details.collect()
    }

    pub async fn notifications(&self, user: &User) -> Result<Vec<NotificationListItem>> {
        let visible = self.visible(user).await?;
        let bot_ids: Vec<_> = visible.iter().map(|(bot, _)| bot.id.to_string()).collect();
        let found = queries::list_notifications(&self.db, &bot_ids, user.id, PAGE_SIZE).await?;
        let titled = found.into_iter().filter_map(|notification| {
            Some(NotificationListItem {
                id: notification.id,
                bot_id: notification.bot_id,
                occurred_at: notification.occurred_at,
                title: notification.title?,
                text: notification.text,
            })
        });

        Ok(titled.collect())
    }

    async fn visible(&self, user: &User) -> Result<Vec<(Bot, BotAccessLevel)>> {
        let bots = self.bots.list().await?;
        let levels = self.access.levels(&bots, Some(user.id)).await?;
        Ok(bots.into_iter().filter_map(|bot| levels.get(&bot.id).map(|level| (bot, *level))).collect())
    }

    async fn add_revisions(&self, user: &User, workflows: &mut [WorkflowDetail]) -> Result {
        let workflow_ids: Vec<_> = workflows.iter().map(|workflow| workflow.subscription.id).collect();
        let latest = queries::list_latest_revisions(&self.db, &workflow_ids).await?.into_iter();
        let mut latest: HashMap<_, _> = latest.map(|revision| (revision.workflow_id, revision)).collect();

        for workflow in workflows {
            if let Some(revision) = latest.remove(&workflow.subscription.id) {
                workflow.revision_id = Some(revision.id);
                workflow.maintenance = self.safeguard.maintenance(revision.delegated);
                workflow.maintenance_goal =
                    (revision.user_id == user.id).then(|| revision.requests.join("\n"));
            }
        }

        Ok(())
    }
}

fn can_edit(level: BotAccessLevel) -> bool {
    level >= BotAccessLevel::Edit
}
