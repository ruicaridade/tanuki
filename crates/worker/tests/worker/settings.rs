use std::collections::BTreeMap;

use tanuki_protocol::ModelChoice;
use tanuki_worker::settings::{SettingsError, WorkerSettings};

use crate::fakes::TOKEN;

fn parse(changes: &[(&str, &str)]) -> Result<WorkerSettings, SettingsError> {
    let mut variables =
        BTreeMap::from([("url", "https://tanuki.example/"), ("token", TOKEN), ("provider", "example")]);
    variables.extend(changes.iter().copied());

    WorkerSettings::parse(variables.into_iter().map(|(name, value)| (name.to_owned(), value.to_owned())))
}

#[test]
fn the_runtime_is_named_after_the_provider() {
    let settings = parse(&[]).unwrap();

    assert_eq!(settings.endpoint(), "https://tanuki.example/plugins/example");
}

#[test]
fn unsafe_settings_are_refused() {
    let cases: [&[(&str, &str)]; 5] = [
        &[("url", "http://tanuki.example")],
        &[("url", "https://user@tanuki.example")],
        &[("url", "https://tanuki.example?query=1")],
        &[("token", "short")],
        &[("name", "Upper")],
    ];

    for changes in cases {
        assert!(parse(changes).is_err(), "{changes:?}");
    }
    assert!(parse(&[("url", "http://127.0.0.1:8000")]).is_ok());
}

#[test]
fn chosen_models_keep_what_the_provider_says_about_them() {
    let described = ModelChoice { deprecated: true, ..ModelChoice::from("model-1") };
    let settings = parse(&[("models", r#"["model-1", "model-2"]"#)]).unwrap();

    let offered = settings.offer(vec![described.clone(), "model-3".into()]).unwrap();

    assert_eq!(offered, [described, "model-2".into()]);
    assert!(parse(&[]).unwrap().offer(Vec::new()).is_err());
}

#[test]
fn the_token_stays_out_of_debug_output() {
    assert!(!format!("{:?}", parse(&[]).unwrap()).contains(TOKEN));
}
