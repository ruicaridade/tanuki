use std::sync::LazyLock;

use include_dir::Dir;
use minijinja::syntax::SyntaxConfig;
use minijinja::{AutoEscape, Environment, UndefinedBehavior, Value};
use serde::Serialize;

use crate::error::Result;

static SYNTAX: LazyLock<SyntaxConfig> = LazyLock::new(|| {
    let mut syntax = SyntaxConfig::builder();
    syntax
        .trim_blocks(true)
        .lstrip_blocks(true)
        .build()
        .expect("a valid syntax")
});

pub struct Prompts(Environment<'static>);

impl Prompts {
    pub fn embedded(directory: &'static Dir<'static>) -> Self {
        let mut environment = Environment::new();
        environment.set_undefined_behavior(UndefinedBehavior::Strict);
        environment.set_auto_escape_callback(|_| AutoEscape::None);
        environment.set_syntax(SYNTAX.clone());
        environment.set_loader(move |name| {
            Ok(directory
                .get_file(name)
                .and_then(|file| file.contents_utf8())
                .map(str::to_owned))
        });
        Self(environment)
    }

    pub fn render(&self, name: &str, values: impl Serialize) -> Result<String> {
        Ok(self
            .0
            .get_template(name)?
            .render(Value::from(minijinja::value::Serde(values)))?
            .trim()
            .to_owned())
    }
}
