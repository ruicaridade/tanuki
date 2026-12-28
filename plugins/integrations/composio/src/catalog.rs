use std::collections::BTreeSet;

use serde::Serialize;
use tanuki_plugin::protocol::{PluginPermission, PluginPermissionGroup, ToolDecision};

use crate::NAME;
use crate::text::text;

const READ: &str = "read";
const WRITE: &str = "write";
const META_PREFIX: &str = "COMPOSIO_";
const BLOCKED_APPS: [&str; 5] = ["composio", "codeinterpreter", "shelltool", "filetool", "workspacetool"];

text!(AppSlug(1..=60, to_lowercase) matching r"^[a-z0-9][a-z0-9_-]*$");
text!(ToolSlug(1..=120, to_uppercase) matching r"^[A-Z0-9][A-Z0-9_-]*$");

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Read,
    Write,
    Unmarked,
}

impl ToolKind {
    pub fn marked(hints: &BTreeSet<&str>) -> Self {
        let reads = hints.contains("readOnlyHint");
        let writes = ["createHint", "updateHint", "destructiveHint"].iter().any(|hint| hints.contains(hint));

        match (reads, writes) {
            (true, false) => Self::Read,
            (false, true) => Self::Write,
            (true, true) | (false, false) => Self::Unmarked,
        }
    }
}

pub struct CatalogTool {
    pub app: AppSlug,
    pub slug: ToolSlug,
    pub kind: ToolKind,
}

impl CatalogTool {
    pub fn is_blocked(&self) -> bool {
        self.slug.starts_with(META_PREFIX) || is_blocked(&self.app)
    }

    pub fn permission(&self) -> PluginPermission {
        let Self { app, slug, kind } = self;
        let (name, at_most) = match kind {
            ToolKind::Read => (read_rule(app), ToolDecision::Allow),
            ToolKind::Write => (write_rule(app), ToolDecision::Allow),
            ToolKind::Unmarked => (write_rule(app), ToolDecision::Approval),
        };
        let reads = matches!(kind, ToolKind::Read);

        PluginPermission {
            name: rule(app, slug),
            description: format!("Run {slug} in {app}"),
            external_write: !reads,
            read_only: reads,
            group: Some(PluginPermissionGroup { name, at_most }),
        }
    }
}

pub fn is_blocked(app: &AppSlug) -> bool {
    let plain = app.replace(['_', '-'], "");
    BLOCKED_APPS.contains(&plain.as_str())
}

pub fn read_rule(app: &AppSlug) -> String {
    rule(app, READ)
}

pub fn write_rule(app: &AppSlug) -> String {
    rule(app, WRITE)
}

fn rule(app: &AppSlug, kind: &str) -> String {
    format!("{NAME}.{app}.{kind}")
}

pub enum Rule {
    Reads,
    Writes,
    Tool(ToolSlug),
}

pub fn read_name(name: &str) -> Option<(AppSlug, Rule)> {
    let (app, rule) = name.strip_prefix(NAME)?.strip_prefix('.')?.split_once('.')?;
    let app: AppSlug = app.parse().ok()?;

    let rule = match rule {
        READ => Rule::Reads,
        WRITE => Rule::Writes,
        slug => Rule::Tool(slug.parse().ok()?),
    };
    Some((app, rule))
}
