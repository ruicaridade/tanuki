mod workshop;

use std::fmt::Display;
use std::time::Duration;

use serde_json::{Value, json};
use tanuki::axum::http::{Method, StatusCode};
use tanuki::clock::{iso_format, utc_now};
use tanuki::prelude::*;
use tanuki::turn::HarnessTurn;
use tanuki_maintenance::events::{
    ApprovalRequired, FailureDetected, RepairApplied, RepairVerified, RunCheckRequested, RunInspected,
    ScheduleCheckRequested, WorkflowActivated,
};
use tanuki_schedules::events::{ScheduleTriggered, trigger_key};
use tanuki_workflows::events::{NotificationDelivered, StepCompleted};

use workshop::{CODE, CapacityMeasured, Workshop, read_id};

const REQUEST: &str = "Notify LOW when fewer than three docks are free.";
const FIXED: &str = "Only labels";

fn work(turn: &HarnessTurn) -> Option<String> {
    let asked = |opening: &str| turn.instructions.contains(opening);

    if asked("Derive independent") {
        let expectations = json!({
            "exact": true,
            "rule": "conditional",
            "event_type": CapacityMeasured::NAME,
            "cases": [
                { "fields": [{ "name": "free", "value": 1 }], "outputs": ["LOW"], "boundary": true },
                { "fields": [{ "name": "free", "value": 4 }], "outputs": [] },
            ],
        });
        return Some(expectations.to_string());
    }

    if asked("You maintain this workflow") {
        assert!(turn.isolated, "a repair runs without tools");
        let repair = json!({ "reason": "Return a bare label", "step_id": "decide", "instruction": FIXED });
        return Some(repair.to_string());
    }

    if asked(FIXED) {
        assert!(turn.isolated, "a decision runs without tools");
        let low = turn.text.contains("low sample") || turn.text.contains(r#""free": 1"#);
        return Some(if low { "LOW" } else { "OK" }.to_owned());
    }

    Some("Draft".to_owned())
}

fn alert(bot: &Bot) -> Value {
    json!([
        { "id": "trigger", "kind": "trigger" },
        {
            "id": "decide",
            "kind": "agent",
            "inputs": ["trigger"],
            "bot_id": bot.id,
            "instruction": "Broken prefix",
            "examples": [
                { "input": "low sample", "expected": "LOW" },
                { "input": "high sample", "expected": "OK" },
            ],
        },
        {
            "id": "notice",
            "kind": "output",
            "delivery": "notification",
            "inputs": ["decide"],
            "input_conditions": { "decide": { "field": "text", "operator": "equals", "value": "LOW" } },
        },
    ])
}

fn failure_key(workflow_id: Uuid, occurrence: impl Display) -> String {
    format!("workflows.failure:{workflow_id}:{occurrence}")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_draft_is_repaired_before_it_goes_live_and_confirmed_by_its_next_run() {
    let workshop = Workshop::open(work).await;
    let plan = json!({
        "title": "Bike alert",
        "event_type": CapacityMeasured::NAME,
        "activate": true,
        "filter": {},
        "graph": { "steps": alert(&workshop.bot) },
    });
    let draft = workshop.ask(REQUEST, "create_workflow", plan).await;
    assert_eq!((&draft["draft"], &draft["verification_pending"]), (&json!(true), &json!(true)));

    let draft_id = read_id(&draft["subscription"]["id"]);
    let repaired = workshop.recovery(draft_id, |found| found["status"] == RepairApplied::NAME).await;
    assert_ne!(read_id(&repaired["workflow_id"]), draft_id);
    assert_eq!(repaired["attempts"], 1);

    let events = repaired["events"].as_array().unwrap();
    let count = |kind: &str| events.iter().filter(|event| event["event_type"] == kind).count();
    assert_eq!(count("workflows.probe.requested"), 3);
    assert_eq!(count("workflows.simulation.completed"), 2);
    assert_eq!(count("workflows.repair.requested"), 1);
    assert_eq!(count("workflows.repair.exhausted"), 0);
    assert_eq!(workshop.notifications().await, Vec::<String>::new());

    let workflow_id = read_id(&repaired["workflow_id"]);
    let run_id = workshop.emit(CapacityMeasured { user_id: workshop.admin.id, free: 1 }).await;
    let deadline = format!("{}:{workflow_id}:{run_id}", RunCheckRequested::NAME);
    workshop.wait_for::<RunCheckRequested>(&deadline).await;

    workshop.outcome::<NotificationDelivered>(workflow_id, run_id, "notice").await;
    workshop.emit(RunCheckRequested { workflow_id, run_id, request_id: None }).await;

    let verified = workshop.recovery(draft_id, |found| found["status"] == RepairVerified::NAME).await;
    assert_eq!(verified["correlation_id"], repaired["correlation_id"]);
    assert_eq!(workshop.notifications().await, ["LOW"]);

    let health = workshop.get("/plugins/maintenance/health").await;
    assert_eq!(read_id(&health[0]["workflow_id"]), workflow_id);
    assert_eq!((&health[0]["applied"], &health[0]["verified"]), (&json!(1), &json!(1)));
    workshop.rehearsal.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn code_a_bot_wrote_runs_only_after_a_person_approves_it() {
    let workshop = Workshop::open(work).await;
    let plan = json!({
        "title": "Bike report",
        "event_type": ScheduleTriggered::NAME,
        "activate": true,
        "filter": { "conditions": [{ "field": "cron", "operator": "equals", "value": "0 8 * * *" }] },
        "graph": { "steps": [
            { "id": "trigger", "kind": "trigger", "text": "Morning" },
            {
                "id": "format",
                "kind": "code",
                "inputs": ["trigger"],
                "source": "def main(inputs):\n    return inputs[0]",
                "policy": CODE,
            },
            { "id": "notice", "kind": "output", "delivery": "notification", "inputs": ["format"] },
        ] },
    });
    let draft = workshop.ask("Report every morning at 8.", "create_workflow", plan).await;
    let draft_id = read_id(&draft["subscription"]["id"]);

    let review = workshop.recovery(draft_id, |found| found["status"] == ApprovalRequired::NAME).await;
    assert_eq!(review["proposal"]["graph"]["steps"][1]["kind"], "code");
    let found = workshop.get("/plugins/workflows").await;
    assert_eq!((&found[0]["draft"], found.as_array().unwrap().len()), (&json!(true), 1));

    let approval = review["approval_id"].as_str().unwrap();
    let path = format!("/plugins/maintenance/{draft_id}/recovery/{approval}/approve");
    let (status, _) = workshop.send(Method::POST, &path, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    workshop.recovery(draft_id, |found| found["status"] == WorkflowActivated::NAME).await;
    assert_eq!(workshop.get("/plugins/workflows").await[0]["draft"], false);
    workshop.rehearsal.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_hears_of_an_outage_once_and_a_good_run_ends_it() {
    let workshop = Workshop::open(work).await;
    let mut missed = Vec::new();

    for _ in 0..4 {
        missed.push(workshop.emit(CapacityMeasured { user_id: workshop.admin.id, free: 1 }).await);
    }

    let steps = json!([
        { "kind": "trigger", "id": "event", "text": "Received" },
        { "kind": "output", "id": "record", "delivery": "activity", "inputs": ["event"] },
    ]);
    let workflow_id = workshop.save(CapacityMeasured::NAME, steps).await;

    for (run_id, runs) in missed.into_iter().zip(1..) {
        workshop.emit(RunCheckRequested { workflow_id, run_id, request_id: None }).await;
        let failure = workshop.wait_for::<FailureDetected>(&failure_key(workflow_id, run_id)).await;
        assert!(failure.incident.failure.starts_with("Completion was not confirmed for step record."));

        let outage = workshop.recovery(workflow_id, |found| found["failed_runs"] == runs).await;
        assert_eq!(outage["outage_notified"], runs >= 3);
        assert_eq!(workshop.notifications().await.len(), usize::from(runs >= 3));
    }

    let run_id = workshop.emit(CapacityMeasured { user_id: workshop.admin.id, free: 1 }).await;
    workshop.outcome::<StepCompleted>(workflow_id, run_id, "record").await;
    workshop.emit(RunCheckRequested { workflow_id, run_id, request_id: None }).await;
    workshop.recovery(workflow_id, |found| found["failed_runs"] == 0).await;
    workshop.rehearsal.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_timer_that_never_fired_is_reported_and_one_that_did_is_not() {
    let workshop = Workshop::open(work).await;
    let at = utc_now() + Duration::from_secs(3);
    let workflow_id = workshop.schedule(&iso_format(&at)).await;
    workshop.wait_for::<ScheduleTriggered>(&trigger_key(workflow_id, at)).await;

    let missed_at = at + Duration::from_secs(1);
    workshop.emit(ScheduleCheckRequested { subscription_id: workflow_id, at: missed_at }).await;

    let missed = iso_format(&missed_at);
    let failure = workshop.wait_for::<FailureDetected>(&failure_key(workflow_id, &missed)).await;
    assert_eq!(failure.incident.failure, "The scheduled trigger was not recorded.");
    assert_eq!(failure.incident.occurrence, missed);
    let warning = format!("workflows.watchdog:{workflow_id}:{missed}");
    assert!(workshop.wait_for::<NotificationDelivered>(&warning).await.watchdog);

    workshop.emit(ScheduleCheckRequested { subscription_id: workflow_id, at }).await;
    let inspected = format!("{}:{workflow_id}:{}", RunInspected::NAME, iso_format(&at));
    workshop.wait_for::<RunInspected>(&inspected).await;
    assert!(workshop.find(&failure_key(workflow_id, iso_format(&at))).await.is_none());
    assert_eq!(workshop.notifications().await.len(), 1);
    workshop.rehearsal.stop().await;
}
