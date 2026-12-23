mod office;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tanuki::clock::{iso_format, utc_now};
use tanuki::prelude::*;
use tanuki_schedules::events::{ScheduleTriggered, trigger_key};
use tanuki_testing::{bot, wait_for};
use tanuki_workflows::events::{BlockReason, NotificationDelivered, StepBlocked, StepReady};

use office::desk::ANSWER;
use office::sentry::{Change, sign};
use office::services::{DOCUMENT, ISSUE, PULL_REQUEST};
use office::{Asking, Office, WORKFLOWS};

const REGRESSED: &str = "sentry.issue.regressed";
const FORMAT: &str = r##"
from pathlib import Path

def main(inputs):
    Path("marker").write_text("first step")
    return "# " + inputs[0]["result"]["text"]
"##;
const JOIN: &str = r#"
from pathlib import Path

def main(inputs):
    assert not Path("marker").exists()
    assert [item["step_id"] for item in inputs] == ["linear", "github", "document"]
    linear, github, document = [item["result"] for item in inputs]
    assert linear["data"]["comment_id"] == "lc"
    assert github["data"]["comment_id"] == 123
    assert document["files"][0]["identifier"] == "doc"
    return " ".join(item["result"]["text"] for item in inputs)
"#;

fn workflow(title: &str, event_type: &str, conditions: Value, steps: Value) -> Value {
    json!({
        "title": title,
        "graph": { "steps": steps },
        "subscription": {
            "event_type": event_type,
            "delivery": "none",
            "filter": { "conditions": conditions },
        },
    })
}

async fn report(office: &Office) -> Value {
    let policy = office.get("/plugins/workflows/capabilities").await["workflow_code"].clone();
    let mut report = workflow(
        "Report",
        ScheduleTriggered::NAME,
        json!([{ "field": "cron", "operator": "equals", "value": "0 8 * * *" }]),
        json!([
            { "kind": "trigger", "id": "trigger" },
            {
                "kind": "agent",
                "id": "agent",
                "inputs": ["trigger"],
                "instruction": "Write",
                "bot_id": office.bot.id,
            },
            { "kind": "code", "id": "format", "inputs": ["agent"], "source": FORMAT, "policy": policy },
            {
                "kind": "output",
                "id": "document",
                "inputs": ["format"],
                "delivery": "plugin",
                "plugin": "google_drive",
                "title": "Report",
                "target": "https://drive.google.com/drive/folders/inbox",
            },
            {
                "kind": "output",
                "id": "github",
                "inputs": ["document"],
                "delivery": "plugin",
                "plugin": "github",
                "target": PULL_REQUEST,
            },
            {
                "kind": "output",
                "id": "linear",
                "inputs": ["document"],
                "delivery": "plugin",
                "plugin": "linear",
                "target": "ENG-12",
            },
            {
                "kind": "code",
                "id": "join",
                "inputs": ["linear", "github", "document"],
                "source": JOIN,
                "policy": policy,
            },
            { "kind": "output", "id": "done", "inputs": ["join"], "delivery": "notification" },
        ]),
    );
    report["subscription"]["instruction"] = "Write".into();
    report
}

fn alter(workflow: &Value, step_id: &str, change: &Value) -> Value {
    let mut altered = workflow.clone();
    let steps = altered["graph"]["steps"].as_array_mut().unwrap();
    let step = steps.iter_mut().find(|step| step["id"] == step_id).unwrap();
    step.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    altered
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_travels_through_code_and_every_output_branch() {
    let office = Office::open().await;
    let offered = office.get("/plugins/workflows/capabilities").await;

    for plugin in ["github", "google_drive", "linear"] {
        assert_eq!(offered["actions"][plugin]["returns_result"], true, "{plugin}");
    }

    let workflow_id = office.save(report(&office).await).await;
    let run_id = office.run_now(workflow_id).await;
    let done = office.outcome::<NotificationDelivered>(workflow_id, run_id, "done").await;
    assert_eq!(done.text, format!("{ISSUE}#comment {PULL_REQUEST}#comment {DOCUMENT}"));

    let mut comments = office.posted.comments.lock().unwrap().clone();
    comments.sort();
    assert_eq!(comments, [format!("github: {DOCUMENT}"), format!("linear: {DOCUMENT}")]);

    let documents = office.posted.documents.lock().unwrap().clone();
    let heading = format!("# {ANSWER}");
    assert_eq!(documents.len(), 1);

    for part in ["text/markdown", &heading, "Report", "inbox"] {
        assert!(documents[0].contains(part), "{part} is missing from {}", documents[0]);
    }

    let notifications = office.get("/plugins/workflows/notifications").await;
    assert_eq!(notifications[0]["text"], *done.text);
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_graph_that_reaches_too_far_is_refused() {
    let office = Office::open().await;
    let report = report(&office).await;
    let mut policy = office.get("/plugins/workflows/capabilities").await["workflow_code"].clone();
    policy["network"] = false.into();

    for (step_id, change, expected) in [
        ("document", json!({ "target": "https://example.org/folders/inbox" }), StatusCode::BAD_REQUEST),
        ("linear", json!({ "target": "FIN-12" }), StatusCode::BAD_REQUEST),
        ("linear", json!({ "plugin": "sentry" }), StatusCode::BAD_REQUEST),
        ("github", json!({ "target": "acme/private#42" }), StatusCode::BAD_REQUEST),
        ("github", json!({ "target": "other/tools#42" }), StatusCode::BAD_REQUEST),
        ("format", json!({ "policy": policy }), StatusCode::BAD_REQUEST),
        ("format", json!({ "inputs": ["join"] }), StatusCode::UNPROCESSABLE_ENTITY),
        ("join", json!({ "inputs": ["document", "document"] }), StatusCode::UNPROCESSABLE_ENTITY),
        ("done", json!({ "unknown": true }), StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let rejected = office.send(Method::POST, WORKFLOWS, alter(&report, step_id, &change)).await;
        assert_eq!(rejected.status, expected, "{step_id} {change}: {}", rejected.text);
    }

    assert_eq!(office.get("/plugins/workflows").await, json!([]));
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_step_that_cannot_deliver_is_blocked_and_reported() {
    let office = Office::open().await;
    let workflow_id = office.save(report(&office).await).await;
    office.give_home(workflow_id).await;

    let connection = "/bots/geppetto/connections/google_drive";
    office.send(Method::DELETE, connection, Value::Null).await.expect(StatusCode::NO_CONTENT);

    let run_id = office.run_now(workflow_id).await;
    let blocked = office.outcome::<StepBlocked>(workflow_id, run_id, "document").await;
    assert_eq!(blocked.reason, Some(BlockReason::Undeliverable));
    assert!(office.posted.comments.lock().unwrap().is_empty());

    let expected = "About the automation you set up here (\"Write\"): \
        The latest run stopped at step document, because its result couldn't be delivered.";
    assert_eq!(office.told(workflow_id).await, expected);
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_timer_delivers_its_text_without_a_model_turn() {
    let office = Office::open().await;
    let at = utc_now() + std::time::Duration::from_secs(3);
    let once = workflow(
        "Once",
        ScheduleTriggered::NAME,
        json!([{ "field": "run_at", "operator": "equals", "value": iso_format(&at) }]),
        json!([
            { "kind": "trigger", "id": "timer", "text": "Release freeze starts now" },
            {
                "kind": "output",
                "id": "ticket",
                "delivery": "plugin",
                "plugin": "linear",
                "target": "ENG-12",
                "inputs": ["timer"],
            },
            { "kind": "output", "id": "done", "delivery": "notification", "inputs": ["ticket"] },
        ]),
    );

    let workflow_id = office.save(once).await;
    let fired = wait_for(&office.running, &trigger_key(workflow_id, at)).await;
    let fired = fired.on::<ScheduleTriggered>().unwrap();
    assert!(fired.occurred_at() >= at);
    assert!(fired.direct);

    let done = office.outcome::<NotificationDelivered>(workflow_id, fired.id(), "done").await;
    assert_eq!(done.text, format!("{ISSUE}#comment"));
    assert_eq!(*office.posted.comments.lock().unwrap(), ["linear: Release freeze starts now"]);
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_drafts_and_activates_only_what_its_connection_allows() {
    let office = Office::open().await;

    let ask = |tool, arguments| office.call(Asking { bot: &office.bot, origin: None }, tool, arguments);
    let monitor = |project: &str| {
        json!({
            "title": "Monitor",
            "text": "Regression",
            "event_type": REGRESSED,
            "filter": { "conditions": [{ "field": "project", "operator": "equals", "value": project }] },
        })
    };
    let refused = ask("notify_on_event", monitor("other")).await;
    assert_eq!(refused.unwrap_err().name(), "InvalidWorkflowError");

    let draft = ask("notify_on_event", monitor("api")).await.unwrap();
    assert_eq!(draft["draft"], true);

    let target = json!({ "draft_id": draft["subscription"]["id"] });
    let active = ask("activate_workflow", target).await.unwrap();
    assert_eq!(active["draft"], false);

    for saved in [draft, active] {
        assert_eq!(saved["simulation"]["runs"][0]["outputs"], json!(["send"]));
    }

    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_cannot_start_its_own_code() {
    let office = Office::open().await;
    let policy = office.get("/plugins/workflows/capabilities").await["workflow_code"].clone();
    let ask = |tool, arguments| office.call(Asking { bot: &office.bot, origin: None }, tool, arguments);
    let plan = |activate: bool| {
        json!({
            "title": "Format",
            "event_type": ScheduleTriggered::NAME,
            "activate": activate,
            "filter": { "conditions": [{ "field": "cron", "operator": "equals", "value": "0 8 * * *" }] },
            "graph": { "steps": [
                { "kind": "trigger", "id": "trigger", "text": "Morning" },
                { "kind": "code", "id": "format", "inputs": ["trigger"], "source": FORMAT, "policy": policy },
                { "kind": "output", "id": "done", "inputs": ["format"], "delivery": "notification" },
            ] },
        })
    };

    let refused = ask("create_workflow", plan(true)).await.unwrap_err();
    assert!(refused.to_string().contains("in the dashboard"), "{refused}");

    let draft = ask("create_workflow", plan(false)).await.unwrap();
    let target = json!({ "draft_id": draft["subscription"]["id"] });
    let refused = ask("activate_workflow", target).await.unwrap_err();
    assert!(refused.to_string().contains("in the dashboard"), "{refused}");
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signal_reaches_a_matching_workflow_once() {
    let office = Office::open().await;
    let reopened = workflow(
        "Reopened",
        REGRESSED,
        json!([{ "field": "environment", "operator": "equals", "value": "production" }]),
        json!([
            { "kind": "trigger", "id": "trigger", "text": "Alert {event}" },
            {
                "kind": "output",
                "id": "post",
                "delivery": "plugin",
                "plugin": "linear",
                "target": "ENG-12",
                "inputs": ["trigger"],
            },
            { "kind": "output", "id": "receipt", "delivery": "notification", "inputs": ["post"] },
        ]),
    );
    office.save(reopened).await;

    let production = Change::REGRESSED;
    assert_eq!(office.regress(production, "00").await, StatusCode::BAD_REQUEST);

    for change in [
        Change { issue: "1", substatus: "new", ..production },
        Change { issue: "2", project: "other", ..production },
        Change { issue: "3", environment: Some("staging"), ..production },
        Change { issue: "4", environment: None, ..production },
        production,
        production,
    ] {
        assert_eq!(office.regress(change, &sign(&change.body())).await, StatusCode::OK);
    }

    assert_eq!(office.next_notification().await, format!("{ISSUE}#comment"));
    let comments = office.posted.comments.clone();
    office.close().await;
    assert_eq!(*comments.lock().unwrap(), ["linear: Alert Sentry issue 42 regressed in api."]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_personal_event_only_starts_its_own_persons_workflow() {
    let office = Office::open().await;
    let steps = json!([
        { "kind": "trigger", "id": "event", "text": "Received" },
        { "kind": "output", "id": "record", "delivery": "activity", "inputs": ["event"] },
    ]);
    office.save(workflow("Track notifications", NotificationDelivered::NAME, json!([]), steps)).await;

    let notification = NotificationDelivered {
        user_id: office.admin.id,
        bot_id: office.bot.id,
        workflow_id: Uuid::now_v7(),
        watchdog: false,
        outage: false,
        title: "Update".to_owned(),
        text: "Ready".to_owned(),
    };
    let warning = NotificationDelivered { watchdog: true, ..notification.clone() };
    let foreign = NotificationDelivered { user_id: Uuid::now_v7(), ..notification.clone() };

    assert_eq!(office.listeners(warning).await, 0);
    assert_eq!(office.listeners(foreign).await, 0);
    assert_eq!(office.listeners(notification).await, 1);
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_workflow_keeps_one_revisioned_value_per_bot() {
    let office = Office::open().await;
    let workflow_id = office.save(report(&office).await).await;
    let ready = StepReady {
        id: Uuid::now_v7(),
        bot_id: office.bot.id,
        workflow_id,
        run_id: Uuid::now_v7(),
        step_id: "agent".parse().unwrap(),
        result_ids: Vec::new(),
        route: format!("{workflow_id}:agent"),
        trigger_type: None,
        trigger_details: None,
    };
    let origin = ready.into_occurrence();
    let write = |value| {
        let change = json!({ "name": "cursor", "value": value, "revision": 0 });
        office.call(Asking { bot: &office.bot, origin: Some(&origin) }, "write_workflow_state", change)
    };

    let saved = write("first").await.unwrap();
    assert_eq!((&saved["revision"], &saved["conflict"]), (&json!(1), &json!(false)));

    let stale = write("second").await.unwrap();
    assert_eq!((&stale["value"], &stale["conflict"]), (&json!("first"), &json!(true)));

    let other = bot("other");
    let asking = Asking { bot: &other, origin: Some(&origin) };
    let isolated = office.call(asking, "read_workflow_state", json!({ "name": "cursor" })).await.unwrap();
    assert_eq!(isolated["value"], Value::Null);
    office.close().await;
}
