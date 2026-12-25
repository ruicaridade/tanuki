use std::collections::BTreeSet;

use tanuki::prelude::*;
use tanuki::schema::control::ControlUpdate;
use tanuki::schema::permission::{Decision, ToolName};
use tanuki::schema::text::text;

use crate::NAME;

const READ: &str = "read";
const WRITE: &str = "write";
const META_PREFIX: &str = "COMPOSIO_";
const BLOCKED_APPS: [&str; 5] = ["composio", "codeinterpreter", "shelltool", "filetool", "workspacetool"];

text!(pub AppSlug(1..=60, lowercase) matching r"^[a-z0-9][a-z0-9_-]*$");
text!(pub ToolSlug(1..=120, uppercase) matching r"^[A-Z0-9][A-Z0-9_-]*$");

#[schema]
pub enum ToolKind {
    #[schemars(description = "Composio marks it as only reading")]
    Read,
    #[schemars(description = "Composio marks it as making changes")]
    Write,
    #[schemars(description = "Composio doesn't say, so it is treated as making changes")]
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
        self.slug.as_str().starts_with(META_PREFIX) || is_blocked(&self.app)
    }

    pub fn permission(&self) -> ToolPermission {
        let Self { app, slug, kind } = self;
        let permission = ToolPermission::new(&format!("{NAME}.{app}.{slug}"), format!("Run {slug} in {app}"));

        match kind {
            ToolKind::Read => permission.read_only().group(read_rule(app), Decision::Allow),
            ToolKind::Write => permission.group(write_rule(app), Decision::Allow),
            ToolKind::Unmarked => permission.group(write_rule(app), Decision::Approval),
        }
    }
}

pub fn is_blocked(app: &AppSlug) -> bool {
    let plain = app.as_str().replace(['_', '-'], "");
    BLOCKED_APPS.contains(&plain.as_str())
}

pub fn read_rule(app: &AppSlug) -> ToolName {
    rule(app, READ)
}

pub fn write_rule(app: &AppSlug) -> ToolName {
    rule(app, WRITE)
}

fn rule(app: &AppSlug, kind: &str) -> ToolName {
    format!("{NAME}.{app}.{kind}").parse().expect("an app slug is short and plain")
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

pub fn permission(name: &str) -> Option<ToolPermission> {
    let (app, rule) = read_name(name)?;

    if is_blocked(&app) {
        return None;
    }

    match rule {
        Rule::Reads => {
            Some(ToolPermission::new(name, format!("Use tools that only read in {app}")).read_only())
        }
        Rule::Writes => Some(ToolPermission::new(name, format!("Use every other tool in {app}"))),
        Rule::Tool(slug) => {
            let tool = CatalogTool { app, slug, kind: ToolKind::Unmarked };
            (!tool.is_blocked()).then(|| tool.permission())
        }
    }
}

pub fn ruled_apps(policy: &ControlUpdate) -> BTreeSet<AppSlug> {
    let grants = policy.tool_grants.iter().filter(|grant| &*grant.plugin == NAME);
    grants.filter_map(|grant| read_name(&grant.tool)).map(|(app, _)| app).collect()
}
