use std::collections::BTreeMap;

use tanuki_protocol::HarnessKind;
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
    assert_eq!(settings.endpoint(), "https://tanuki.example/plugins/bedrock");
}

#[test]
fn unsafe_settings_are_refused() {
    let cases: [&[(&str, &str)]; 6] = [
        &[("url", "http://tanuki.example")],
        &[("url", "https://user@tanuki.example")],
        &[("url", "https://tanuki.example?query=1")],
        &[("token", "short")],
        &[("models", "[]")],
        &[("name", "Upper")],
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
