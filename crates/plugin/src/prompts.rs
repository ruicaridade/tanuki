use minijinja::syntax::SyntaxConfig;
use minijinja::value::Serde;
use minijinja::{Environment, UndefinedBehavior};
use serde::Serialize;

use crate::refusal::{Refusal, Result};

pub fn render(template: &str, values: impl Serialize) -> Result<String> {
    let mut prompts = Environment::new();
    let syntax = SyntaxConfig::builder().trim_blocks(true).lstrip_blocks(true).build();
    prompts.set_syntax(syntax.expect("a valid syntax"));
    prompts.set_undefined_behavior(UndefinedBehavior::Strict);

    let rendered = prompts.render_str(template, minijinja::Value::from(Serde(values)));
    Ok(rendered.map_err(Refusal::permanent)?.trim().to_owned())
}
