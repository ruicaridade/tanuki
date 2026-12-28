use serde_json::{Value, json};
use tanuki::prelude::*;
use tanuki_workflows::schema::{EventMessageCreate, SimulationDetail, WorkflowGraph};
use tanuki_workflows::simulation::simulate;

fn check() -> Value {
    json!({
        "kind": "agent",
        "id": "check",
        "inputs": ["start"],
        "bot_id": Uuid::now_v7(),
        "instruction": "Check",
    })
}

fn slack(inputs: &[&str], conditions: Value) -> Value {
    json!({
        "kind": "output",
        "id": "slack",
        "delivery": "plugin",
        "plugin": "slack",
        "target": "C12345",
        "inputs": inputs,
        "input_conditions": conditions,
    })
}

fn alarm() -> Value {
    let alert = json!({ "check": { "field": "text", "operator": "starts_with", "value": "ALERT" } });
    let failure = json!({ "check": { "field": "text", "operator": "equals", "value": "FAILED" } });
    let notify = json!({
        "kind": "output",
        "id": "notify",
        "delivery": "notification",
        "inputs": ["check"],
        "input_conditions": failure,
    });
    graph([check(), slack(&["check"], alert), notify])
}

fn graph(steps: impl IntoIterator<Item = Value>) -> Value {
    let trigger = json!({ "kind": "trigger", "id": "start" });
    let steps: Vec<_> = [trigger].into_iter().chain(steps).collect();
    json!({ "steps": steps })
}

fn run(graph: &Value, cases: Value) -> SimulationDetail {
    let request = json!({ "graph": graph, "cases": cases });
    simulate(&serde_json::from_value(request).unwrap())
}

fn outputs(report: &SimulationDetail) -> Vec<Vec<&str>> {
    report.runs.iter().map(|run| run.outputs.iter().map(|id| id.as_str()).collect()).collect()
}

#[test]
fn a_decision_becomes_examples_that_send_or_stay_quiet() {
    let message: EventMessageCreate = serde_json::from_value(json!({
        "title": "Maintenance",
        "text": "SKIP",
        "event_type": "fleet.car.checked",
        "filter": {},
        "decision": {
            "instruction": "Alert for a late check.",
            "examples": [{ "input": "due", "send": true }, { "input": "early", "send": false }],
        },
    }))
    .unwrap();

    let graph: WorkflowGraph = message.plan(Uuid::now_v7()).unwrap().graph;
    let decision = graph.decisions().next().unwrap();
    let examples = &decision.examples;
    assert_eq!(examples.iter().map(|example| &*example.expected).collect::<Vec<_>>(), ["SKIP", "QUIET"]);

    let cases = examples.iter().map(|example| {
        json!({ "name": example.input, "results": { &*decision.id: { "text": example.expected } } })
    });
    let report = run(&serde_json::to_value(&graph).unwrap(), cases.collect());
    assert_eq!(outputs(&report), [vec!["send"], vec![]]);
}

#[test]
fn each_answer_reaches_only_its_own_output() {
    let answers = json!([
        { "name": "quiet", "results": { "check": { "text": "QUIET" } }, "expected_outputs": [] },
        { "name": "alert", "results": { "check": { "text": "ALERT API-42" } }, "expected_outputs": ["slack"] },
        { "name": "failed", "results": { "check": { "text": "FAILED" } }, "expected_outputs": ["notify"] },
    ]);
    let report = run(&alarm(), answers);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(outputs(&report), [vec![], vec!["slack"], vec!["notify"]]);

    let offline = run(&alarm(), json!([{ "name": "offline", "blocked": ["check"] }]));
    let blocked: Vec<_> = offline.runs[0].blocked.iter().map(|id| id.as_str()).collect();
    assert_eq!(blocked, ["check", "notify", "slack"]);
}

#[test]
fn an_unconditional_input_that_bypasses_a_condition_is_reported() {
    let mut route = check();
    route["id"] = "route".into();
    route["inputs"] = json!(["check"]);
    let alert = json!({ "route": { "field": "text", "operator": "equals", "value": "ALERT" } });
    let graph = graph([check(), route, slack(&["check", "route"], alert)]);

    let quiet =
        json!({ "name": "quiet", "results": { "route": { "text": "QUIET" } }, "expected_outputs": [] });
    let report = run(&graph, json!([quiet]));
    assert_eq!(outputs(&report), [["slack"]]);
    assert_eq!(report.errors.len(), 2, "{:?}", report.errors);
}

#[test]
fn a_condition_on_structured_data_is_probed_without_cases() {
    let some = json!({ "check": { "field": "data.count", "operator": "greater_than", "value": 0 } });
    let report = run(&graph([check(), slack(&["check"], some)]), json!([]));
    assert_eq!(outputs(&report), [vec![], vec!["slack"]]);
}
