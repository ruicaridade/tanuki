mod acceptance;
mod answers;
mod audits;
mod contracts;
mod deadlines;
mod errors;
pub mod events;
mod evidence;
mod models;
mod notices;
mod outages;
pub mod policy;
mod prompts;
mod proposals;
mod queries;
mod repairs;
mod reports;
mod reviews;
mod routes;
pub mod schema;
mod timers;
mod tools;
mod verification;
mod verifier;
mod watchdog;

use tanuki::hooks::Hook;
use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;
use tanuki::schema::access::TurnInitiator;
use tanuki::schema::turn::TurnInput;
use tanuki::services::Notices;
use tanuki_schedules::events::{ScheduleTriggered, TimerReviewRequested};
use tanuki_workflows::events::{DraftDeleted, StepBlocked, WorkflowReviewRequested};
use tanuki_workflows::gate::RunningWorkflow;
use tanuki_workflows::listener::{self, TriggerListener};

use crate::answers::{AUDIT_CONVERSATION, Answer, REVIEW_CONVERSATION, answers};
use crate::audits::Audits;
use crate::deadlines::Deadlines;
use crate::events::{
    ApprovalRequired, AuditRequested, FailureDetected, OutageCheckRequested, RecoveryEvent, RepairApproved,
    RepairExhausted, RepairProposed, ReviewExpired, ReviewTurn, RunCheckRequested, RunInspected,
    ScheduleCheckRequested, SimulationCompleted, VerificationInconclusive, VerificationRequested,
    WorkflowActivated,
};
use crate::outages::Outages;
use crate::policy::MaintenancePolicy;
use crate::repairs::Repairs;
use crate::reports::Reports;
use crate::reviews::Reviews;
use crate::tools::MaintenanceTool;
use crate::verifier::Verifier;
use crate::watchdog::Watchdog;

static MIGRATIONS: Migrator = sqlx::migrate!();

const ACTIVATED: &str = "It passed its checks and is live now.";
const OWN_REPORTS: [&str; 2] = ["maintenance.report_", "workflows.report_"];

#[plugin("maintenance", previous_names("workflows", "schedules", "dashboard"), roles(TurnSource, HookSource))]
#[derive(Clone, Default)]
pub struct Maintenance {
    policy: MaintenancePolicy,
}

impl Maintenance {
    pub fn new(policy: MaintenancePolicy) -> Result<Self> {
        policy.check()?;
        Ok(Self { policy })
    }
}

#[async_trait]
impl Plugin for Maintenance {
    fn permissions(&self) -> Vec<ToolPermission> {
        MaintenanceTool::permissions()
    }

    fn handles(&self) -> Vec<&'static Kind> {
        vec![WorkflowReviewRequested::kind(), TimerReviewRequested::kind()]
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        self.policy.check_models(&starting.context.models)?;
        starting.supply(Arc::new(self.policy.clone()));
        Ok(())
    }

    async fn turn(&self, scope: &Scope, _context: &ToolContext) -> Result<PluginTurn> {
        let reports = scope.get::<Reports>().await?;
        Ok(PluginTurn::default().tool(Arc::new(MaintenanceTool::new(reports))))
    }
}

#[async_trait]
impl TurnSource for Maintenance {
    fn show_instructions_to_editors(&self) -> bool {
        true
    }

    fn internal(&self) -> bool {
        true
    }

    async fn compose_turn(&self, scope: &Scope, event: &Occurrence, bot: &Bot) -> Result<Option<TurnInput>> {
        let Some(turn) = event.on::<dyn ReviewTurn>() else {
            return Ok(None);
        };
        let incident = turn.incident();
        if incident.bot_id != bot.id {
            return Ok(None);
        }

        let review_id = event.on::<AuditRequested>().map_or(event.id(), |audit| audit.review_id);
        if queries::find_recovery(scope.db(), incident.workflow_id).await? != Some(review_id) {
            return Ok(None);
        }

        prompts::review_input(event)
    }

    async fn initiator(&self, _scope: &Scope, _event: &Occurrence) -> Result<Option<TurnInitiator>> {
        Ok(None)
    }
}

#[async_trait]
impl TriggerListener for Maintenance {
    const PREFIX: &'static str = "watch:";

    async fn triggered(&self, workflow: &RunningWorkflow, event: &Occurrence, scope: &Scope) -> Result {
        let deadlines = scope.get::<Deadlines>().await?;
        deadlines.watch_run(workflow.subscription.id, event, None).await
    }
}

#[async_trait]
impl HookSource for Maintenance {
    async fn matching(&self, db: &Db, event: &Occurrence) -> Result<Vec<Hook>> {
        if event.is::<dyn Conversational>() {
            return Ok(Vec::new());
        }

        listener::listen(self, db, event).await
    }

    fn resolve(&self, name: &str) -> Option<Hook> {
        listener::resolve(self, name)
    }
}

#[hooks]
impl Maintenance {
    #[hook]
    async fn accept_workflow(&self, event: On<WorkflowReviewRequested>, verifier: Dep<Verifier>) -> Result {
        verifier.accept_workflow(&event).await
    }

    #[hook]
    async fn stage_timer(&self, event: On<TimerReviewRequested>, verifier: Dep<Verifier>) -> Result {
        verifier.accept_timer(&event).await
    }

    #[hook(partition = authoring_partition)]
    async fn verify_draft(&self, event: On<VerificationRequested>, verifier: Dep<Verifier>) -> Result {
        verifier.verify(&event).await
    }

    #[hook(when = |event| answers(event, REVIEW_CONVERSATION))]
    async fn review_result(
        &self,
        event: On<dyn TurnEvent>,
        reviews: Dep<Reviews>,
        repairs: Dep<Repairs>,
    ) -> Result {
        let Some(answer) = Answer::read(&event) else {
            return Ok(());
        };

        match reviews.find_answered(&event, &answer).await? {
            Some(step) => repairs.receive(step, answer).await,
            None => Ok(()),
        }
    }

    #[hook]
    async fn expire_review(
        &self,
        event: On<ReviewExpired>,
        reviews: Dep<Reviews>,
        repairs: Dep<Repairs>,
    ) -> Result {
        match reviews.find_expired(&event).await? {
            Some(step) => repairs.expire(step).await,
            None => Ok(()),
        }
    }

    #[hook]
    async fn forget_draft(&self, event: On<DraftDeleted>, reviews: Dep<Reviews>) -> Result {
        reviews.forget(event.draft_id).await
    }

    #[hook]
    async fn forget_review(&self, event: On<BotSubscriptionDeleted>, reviews: Dep<Reviews>) -> Result {
        reviews.forget(event.subscription_id).await
    }

    #[hook(partition = |event| availability_partition(event.incident.workflow_id))]
    async fn begin_repair(&self, event: On<FailureDetected>, repairs: Dep<Repairs>) -> Result {
        repairs.begin(&event).await
    }

    #[hook]
    async fn test_proposal(&self, event: On<RepairProposed>, repairs: Dep<Repairs>) -> Result {
        repairs.consider(&event).await
    }

    #[hook]
    async fn apply_verified(&self, event: On<SimulationCompleted>, repairs: Dep<Repairs>) -> Result {
        repairs.conclude(&event).await
    }

    #[hook]
    async fn apply_approved(&self, event: On<RepairApproved>, repairs: Dep<Repairs>) -> Result {
        repairs.apply_approved(&event).await
    }

    #[hook(when = needs_attention)]
    async fn notify_exhausted(&self, event: On<dyn RecoveryEvent>, repairs: Dep<Repairs>) -> Result {
        repairs.report(&event).await
    }

    #[hook]
    async fn announce_activation(&self, event: On<WorkflowActivated>, notices: Dep<dyn Notices>) -> Result {
        let topic = format!("activated:{}", event.id());
        notices.tell_home(event.incident.workflow_id, event.occurrence(), ACTIVATED, &topic).await
    }

    #[hook(when = |event| event.event_type == ScheduleTriggered::NAME)]
    async fn watch(&self, event: On<BotSubscriptionCreated>, deadlines: Dep<Deadlines>) -> Result {
        deadlines.arm(event.subscription_id, None).await
    }

    #[hook]
    async fn watch_next(&self, event: On<ScheduleCheckRequested>, deadlines: Dep<Deadlines>) -> Result {
        deadlines.arm(event.subscription_id, Some(event.at)).await
    }

    #[hook]
    async fn restore_checks(&self, _event: On<TanukiStarted>, deadlines: Dep<Deadlines>) -> Result {
        deadlines.restore().await
    }

    #[hook(when = |event| event.manual())]
    async fn watch_manual(&self, event: On<dyn TimedTrigger>, deadlines: Dep<Deadlines>) -> Result {
        match event.subscription_id() {
            Some(workflow_id) => deadlines.watch_run(workflow_id, event.occurrence(), None).await,
            None => Ok(()),
        }
    }

    #[hook(when = |event| event.subscription_id.is_some())]
    async fn watch_conversation(&self, event: On<BotTurnRequested>, deadlines: Dep<Deadlines>) -> Result {
        deadlines.watch_turn(&event).await
    }

    #[hook]
    async fn check_schedule(&self, event: On<ScheduleCheckRequested>, watchdog: Dep<Watchdog>) -> Result {
        watchdog.check_schedule(&event).await
    }

    #[hook]
    async fn check_run(&self, event: On<RunCheckRequested>, watchdog: Dep<Watchdog>) -> Result {
        watchdog.check_run(&event).await
    }

    #[hook]
    async fn report_blocked(&self, event: On<StepBlocked>, watchdog: Dep<Watchdog>) -> Result {
        watchdog.report_blocked(&event).await
    }

    #[hook(when = |event| event.turn.origin_plugin.is_some())]
    async fn report_failed_turn(&self, event: On<BotTurnFailed>, watchdog: Dep<Watchdog>) -> Result {
        watchdog.report_turn(&event).await
    }

    #[hook(when = |event| !OWN_REPORTS.iter().any(|report| event.hook.starts_with(report)))]
    async fn report_failed_action(&self, event: On<HookFailed>, watchdog: Dep<Watchdog>) -> Result {
        watchdog.report_action(&event).await
    }

    #[hook]
    async fn check_outage(&self, event: On<OutageCheckRequested>, outages: Dep<Outages>) -> Result {
        outages.escalate(&event).await
    }

    #[hook(partition = |event| availability_partition(event.workflow_id))]
    async fn resolve_outage(&self, event: On<RunInspected>, outages: Dep<Outages>) -> Result {
        outages.resolve(&event).await
    }

    #[hook(
        when = |event| event.priority > 0 || event.comparison.is_some(),
        partition = |event| audit_partition(event.bot_id)
    )]
    async fn sample_run(&self, event: On<RunInspected>, audits: Dep<Audits>) -> Result {
        audits.sample(&event).await
    }

    #[hook(
        when = |event| answers(event, AUDIT_CONVERSATION),
        partition = |event| audit_partition(event.turn().bot_id)
    )]
    async fn audit_result(&self, event: On<dyn TurnEvent>, audits: Dep<Audits>) -> Result {
        audits.receive(&event).await
    }
}

fn needs_attention(review: &On<dyn RecoveryEvent>) -> bool {
    let review = review.occurrence();
    review.is::<RepairExhausted>()
        || review.is::<ApprovalRequired>()
        || review.is::<VerificationInconclusive>()
}

fn authoring_partition(request: &On<VerificationRequested>) -> String {
    let conversation = request.authoring_conversation.clone().filter(|conversation| !conversation.is_empty());
    let conversation = conversation.unwrap_or_else(|| request.id().to_string());
    format!("{}:{conversation}", request.incident.bot_id)
}

fn availability_partition(workflow_id: Uuid) -> String {
    format!("availability:{workflow_id}")
}

fn audit_partition(bot_id: Uuid) -> String {
    format!("workflow-audits:{bot_id}")
}
