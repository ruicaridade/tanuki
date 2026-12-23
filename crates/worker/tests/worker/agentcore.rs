use std::sync::Arc;

use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use tanuki_protocol::{Assignment, EnvironmentKind, Placement, Progress, WorkspaceKind};
use tanuki_worker::environments::Environment;
use tanuki_worker::environments::agentcore::{AgentCoreHost, AgentCoreRuntime};
use tanuki_worker::harnesses::pydantic_ai::PydanticHarness;
use tanuki_worker::models::BedrockModels;
use tanuki_worker::workspaces::CodeInterpreter;

use crate::fake_aws::{FakeAws, configuration};
use crate::fake_core::FakeCore;
use crate::fakes::{assignment, listen};

const PLACEMENT: Placement = Placement {
    environment: EnvironmentKind::AgentCore,
    workspace: WorkspaceKind::CodeInterpreter,
    offline: true,
};

async fn host(core: &FakeCore, aws: &FakeAws) -> String {
    let harness = PydanticHarness::new(
        BedrockModels::new(&aws.configuration()),
        CodeInterpreter::new(&aws.configuration()),
    );
    let host =
        AgentCoreHost::new(harness, &core.url).with_workflow(CodeInterpreter::new(&aws.configuration()));

    listen(host.application()).await
}

fn job() -> Assignment {
    Assignment {
        placement: PLACEMENT,
        ..assignment("bedrock", &[])
    }
}

async fn invoke(url: &str, payload: Value) -> (StatusCode, Value) {
    let reply = Client::new()
        .post(format!("{url}/invocations"))
        .json(&payload)
        .send()
        .await
        .unwrap();
    let status = reply.status();

    (status, reply.json().await.unwrap_or_default())
}

#[tokio::test]
async fn a_turn_goes_through_the_runtime_and_back() {
    let (core, aws) = (FakeCore::start().await, FakeAws::start().await);
    aws.says("Rain.");
    let host = host(&core, &aws).await;
    let forwarded = listen(forwarding(host)).await;
    let runtime = AgentCoreRuntime::new(&configuration(&forwarded), "arn:aws:runtime/tanuki");
    let channel = core.channel(job());
    channel.send(Progress::Started).await.unwrap();

    let result = runtime.execute(&channel).await.unwrap();

    assert_eq!(result.output, "Rain.");
    assert_eq!(channel.sequence().await, core.records().events.len() as u64);
    channel.send(Progress::Completed(result)).await.unwrap();
    assert!(core.result().is_some());
}

fn forwarding(host: String) -> axum::Router {
    use axum::body::Bytes;
    use axum::extract::State;
    use axum::routing::post;

    let forward = async |State(host): State<Arc<String>>, body: Bytes| {
        let reply = Client::new()
            .post(format!("{host}/invocations"))
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await
            .unwrap();
        (
            [("content-type", "application/json")],
            reply.bytes().await.unwrap(),
        )
    };
    axum::Router::new()
        .route("/runtimes/{arn}/invocations", post(forward))
        .with_state(Arc::new(host))
}

#[tokio::test]
async fn the_host_runs_offline_workflow_commands() {
    let (core, aws) = (FakeCore::start().await, FakeAws::start().await);
    let url = host(&core, &aws).await;
    let command = json!({"command": ["echo", "it's", "$HOME"], "timeout": 5, "offline": true});

    let (status, output) = invoke(&url, command).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        output,
        json!({"exit_code": 0, "stdout": "it's $HOME\n", "stderr": ""})
    );
    assert_eq!(aws.records().stopped, 1);
}

#[tokio::test]
async fn the_host_refuses_what_it_cannot_isolate() {
    let (core, aws) = (FakeCore::start().await, FakeAws::start().await);
    let url = host(&core, &aws).await;
    let online = json!({"command": ["true"], "timeout": 5, "offline": false});
    let endless = json!({"command": ["true"], "timeout": 601, "offline": true});
    let local = json!({"assignment": assignment("bedrock", &[]), "sequence": 0});

    assert_eq!(invoke(&url, online).await.0, StatusCode::FORBIDDEN);
    assert_eq!(invoke(&url, endless).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invoke(&url, local).await.0, StatusCode::FORBIDDEN);
    assert!(core.records().events.is_empty());

    let health = Client::new().get(format!("{url}/ping")).send().await.unwrap();
    assert_eq!(
        health.json::<Value>().await.unwrap(),
        json!({"status": "Healthy"})
    );
}
