use std::collections::BTreeMap;
use std::path::Path;

use tanuki_protocol::{EnvironmentKind, HarnessKind, WorkspaceKind};
use tanuki_worker::settings::{SettingsError, WorkerSettings};

use crate::fakes::TOKEN;

fn parse(changes: &[(&str, &str)]) -> Result<WorkerSettings, SettingsError> {
    let mut variables =
        BTreeMap::from([("url", "https://tanuki.example/"), ("token", TOKEN), ("models", r#"["model-1"]"#)]);
    variables.extend(changes.iter().copied());

    WorkerSettings::parse(variables.into_iter().map(|(name, value)| (name.to_owned(), value.to_owned())))
}

#[test]
fn defaults_describe_a_local_bedrock_worker() {
    let settings = parse(&[]).unwrap();

    assert_eq!(settings.harness, HarnessKind::Rig);
    assert_eq!(settings.workspace_dir, Path::new("workspaces"));
    assert_eq!(settings.placement.environment, EnvironmentKind::Local);
    assert_eq!(settings.endpoint(), "https://tanuki.example/plugins/bedrock");
}

#[test]
fn placement_is_json() {
    let settings = parse(&[
        ("placement", r#"{"environment": "agentcore", "workspace": "code_interpreter", "offline": true}"#),
        ("runtime_arn", "arn:aws:bedrock-agentcore:eu-west-1:1:runtime/tanuki"),
    ])
    .unwrap();

    assert_eq!(settings.placement.workspace, WorkspaceKind::CodeInterpreter);
    assert!(settings.placement.offline);
}

#[test]
fn the_shell_may_use_more_paths() {
    let settings =
        parse(&[("readable_paths", r#"["/opt/tools"]"#), ("writable_paths", r#"["/var/cache/pip"]"#)])
            .unwrap();

    assert_eq!(settings.shell_paths.readable, [Path::new("/opt/tools")]);
    assert_eq!(settings.shell_paths.writable, [Path::new("/var/cache/pip")]);
}

#[test]
fn unsafe_settings_are_refused() {
    let sandboxed = r#"{"workspace": "code_interpreter"}"#;
    let cases: [&[(&str, &str)]; 11] = [
        &[("url", "http://tanuki.example")],
        &[("url", "https://user@tanuki.example")],
        &[("url", "https://tanuki.example?query=1")],
        &[("token", "short")],
        &[("models", "[]")],
        &[("name", "Upper")],
        &[("harness", "claude"), ("placement", sandboxed)],
        &[("runtime_arn", "arn:aws:bedrock-agentcore:eu-west-1:1:runtime/tanuki")],
        &[("placement", r#"{"environment": "agentcore"}"#)],
        &[("readable_paths", r#"["shared"]"#)],
        &[("writable_paths", r#"["../cache"]"#)],
    ];

    for changes in cases {
        assert!(parse(changes).is_err(), "{changes:?}");
    }
    assert!(parse(&[("url", "http://127.0.0.1:8000")]).is_ok());
}

#[test]
fn the_token_stays_out_of_debug_output() {
    assert!(!format!("{:?}", parse(&[]).unwrap()).contains(TOKEN));
}
