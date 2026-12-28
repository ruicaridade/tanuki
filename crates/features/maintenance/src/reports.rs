use std::collections::{HashMap, HashSet};

use chrono::TimeDelta;
use tanuki::clock::utc_now;
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::prelude::*;
use tanuki::queries::bot as bots;
use tanuki::schema::subscription::SubscriptionOrigin;
use tanuki::services::Access;
use tanuki_workflows::library::WorkflowLibrary;
use tanuki_workflows::revisions::WorkflowRevisions;

use crate::events::{
    ApprovalRequired, FailureDetected, Incident, RecoveryEvent, RepairApplied, RepairExhausted,
    RepairVerified, VerificationInconclusive,
};
use crate::outages::Outages;
use crate::queries;
use crate::reviews::Reviews;
use crate::schema::{HealthWindow, RecoveryDetail, RepairHistory, RepairRecord, WorkflowHealthListItem};

const OUTCOMES: [&str; 4] =
    [RepairApplied::NAME, RepairVerified::NAME, RepairExhausted::NAME, VerificationInconclusive::NAME];
const RECENT_NOTES: usize = 5;

#[derive(Service)]
pub struct Reports {
    db: Db,
    events: EventSink,
    access: Dep<dyn Access>,
    reviews: Dep<Reviews>,
    outages: Dep<Outages>,
    library: Dep<WorkflowLibrary>,
    revisions: Dep<WorkflowRevisions>,
}

impl Reports {
    pub async fn history(
        &self,
        bot: &Bot,
        user: &User,
        visibility: &str,
        workflow_id: Option<Uuid>,
    ) -> Result<RepairHistory> {
        self.access.require(bot, Some(user.id), BotAccessLevel::Edit).await?;

        let visible = [visibility.to_owned(), PUBLIC_MEMORY_ACTOR.to_owned()];
        let revision_ids = self.revisions.list_readable(bot.id, user.id, &visible, workflow_id).await?;
        let mut incidents = HashSet::new();
        let mut records = Vec::new();

        for event_id in queries::list_repair_records(&self.db, &revision_ids, &OUTCOMES).await? {
            let Some(outcome) = self.events.get_as::<dyn RecoveryEvent>(event_id).await? else {
                continue;
            };
            let own = outcome.incident().user_id == user.id && outcome.incident().bot_id == bot.id;

            if own && incidents.insert(outcome.chain_id()) {
                records.push(describe(&outcome));
            }
        }

        Ok(RepairHistory { records })
    }

    pub async fn recovery(&self, user: &User, workflow_id: Uuid) -> Result<Option<RecoveryDetail>> {
        let mut workflow_id = workflow_id;

        loop {
            let workflow = self.revisions.find(workflow_id).await?;
            let revision_id = workflow.and_then(|workflow| workflow.revision_id()).unwrap_or(workflow_id);
            let outage = self.outages.find_latest(revision_id).await?;
            let outage = outage.filter(|outage| outage.incident.user_id == user.id);

            let review = match self.reviews.find_review(workflow_id).await? {
                Some(review) => Some(review),
                None => outage.as_ref().and_then(|outage| outage.occurrence().on()),
            };
            let Some(review) = review.filter(|review| review.incident().user_id == user.id) else {
                return Ok(None);
            };
            let incident = review.incident();
            if !self.can_edit(user, incident.bot_id).await? {
                return Ok(None);
            }

            if incident.workflow_id != workflow_id {
                workflow_id = incident.workflow_id;
                continue;
            }

            let proposal = review.occurrence().is::<ApprovalRequired>().then_some(incident);
            return Ok(Some(RecoveryDetail {
                failed_runs: outage.as_ref().map_or(0, |outage| outage.failed_runs),
                outage_notified: outage.is_some_and(|outage| outage.notified),
                workflow_id,
                correlation_id: review.chain_id(),
                status: review.occurrence().name().to_owned(),
                attempts: incident.attempt,
                cost_usd: incident.cost,
                events: queries::list_recovery_events(&self.db, review.chain_id()).await?,
                missed: self.list_missed(incident).await?,
                approval_id: proposal.map(|_| review.id()),
                reason: proposal.and_then(|proposal| proposal.approval.clone()),
                proposal: proposal.and_then(|proposal| proposal.plan.clone()),
            }));
        }
    }

    pub async fn health(&self, user: &User, window: HealthWindow) -> Result<Vec<WorkflowHealthListItem>> {
        let workflows = self.library.workflows(user).await?.into_iter();
        let workflow_ids: Vec<_> = workflows
            .filter(|workflow| workflow.subscription.origin != SubscriptionOrigin::System)
            .map(|workflow| workflow.subscription.id)
            .collect();
        if workflow_ids.is_empty() {
            return Ok(Vec::new());
        }

        let recorded = self.library.families(user, &workflow_ids).await?.into_iter();
        let workflows: HashMap<String, Uuid> =
            recorded.map(|(family_id, workflow_id)| (family_id.to_string(), workflow_id)).collect();
        let families: Vec<_> = workflows.keys().cloned().collect();
        let since = utc_now() - TimeDelta::days(window.days());

        let counts = queries::list_health_counts(&self.db, user.id, &families, since).await?;
        let costs = queries::list_health_costs(&self.db, user.id, &families, since).await?;
        let mut costs: HashMap<_, _> = costs.into_iter().map(|cost| (cost.family.clone(), cost)).collect();

        let items = counts.into_iter().filter_map(|counted| {
            let workflow_id = *workflows.get(&counted.family)?;
            let cost = costs.remove(&counted.family).unwrap_or_default();

            Some(WorkflowHealthListItem {
                workflow_id,
                last_activity: counted.last_activity,
                runs: counted.runs,
                failures: counted.failures,
                attempts: counted.attempts,
                applied: counted.applied,
                approved: counted.approved,
                verified: counted.verified,
                notices: counted.notices,
                audits: counted.audits,
                matches: counted.matches,
                mismatches: counted.mismatches,
                verification_cost: cost.verification,
                repair_cost: cost.repair,
                audit_cost: cost.audit,
                unpriced: cost.unpriced,
            })
        });
        Ok(items.collect())
    }

    async fn can_edit(&self, user: &User, bot_id: Uuid) -> Result<bool> {
        match bots::find_bot_by_id(&self.db, bot_id).await? {
            Some(bot) => self.access.allows(&bot, Some(user.id), BotAccessLevel::Edit).await,
            None => Ok(false),
        }
    }

    async fn list_missed(&self, incident: &Incident) -> Result<Vec<String>> {
        let family_id = incident.family_id.unwrap_or(incident.workflow_id);
        let mut missed = Vec::new();

        for event_id in queries::list_failures(&self.db, family_id).await? {
            let failure = self.events.get_as::<FailureDetected>(event_id).await?;

            if let Some(failure) = failure.filter(|failure| failure.incident.user_id == incident.user_id) {
                missed.push(format!("{} · {}", failure.incident.occurrence, failure.incident.failure));
            }
        }

        Ok(missed)
    }
}

fn describe(outcome: &On<dyn RecoveryEvent>) -> RepairRecord {
    let incident = outcome.incident();
    let recent = incident.history.len().saturating_sub(RECENT_NOTES);

    RepairRecord {
        workflow_id: incident.workflow_id,
        title: incident.title.clone(),
        revision_id: incident.revision_id,
        outcome: outcome.occurrence().name().to_owned(),
        occurrence: incident.occurrence.clone(),
        failure: incident.baseline_failure.as_ref().unwrap_or(&incident.failure).clone(),
        attempts: incident.attempt,
        history: incident.history[recent..].to_vec(),
    }
}
