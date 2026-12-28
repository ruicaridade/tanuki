use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sqlx::migrate::Migrator;
use tanuki::event::Registered;
use tanuki::http::Method;
use tanuki::inventory;
use tanuki::prelude::*;
use tanuki::protocol::PLUGIN_MANIFEST;
use tanuki::schema::{JsonObject, parse};
use tanuki::skills::SkillDirectory;
use tanuki::tool::{ToolScope, ToolSpec};
use tokio::fs;

use crate::hosted::database::RECORD;
use crate::hosted::events::{self, HostedKind, Role};
use crate::hosted::fields::Fields;
use crate::hosted::manifest::{
    ChannelsManifest, ChatManifest, HookManifest, Manifest, RouteAccess, RouteManifest, ToolManifest,
};
use crate::hosted::permissions::OpenPermissions;
use crate::hosted::template::{self, Template};
use crate::hosted::web::{self, METHODS};

const SKILLS: &str = "skills";
const MIGRATIONS: &str = "migrations";
const PAGES: &str = "pages";
const PAGES_MANIFEST: &str = "manifest.json";
const LARGEST_PAGES: u64 = 16 * 1024 * 1024;
const CORE_CRATE: &str = "tanuki";
const DERIVED: [&str; 10] = [
    "post_message",
    "end_turn",
    "post_reply",
    "post_notice",
    "refuse_access",
    "mark_hop_limit",
    "record_lost_reply",
    "repeat_notice",
    "post_to_channel",
    "record_lost_channel_message",
];
const SECRETS: [&str; 3] = ["TANUKI_DATABASE_URL", "TANUKI_SECRET_KEY", "TANUKI_PLUGIN_HOST_TOKEN"];

#[derive(Debug, thiserror::Error, Failure)]
#[error("{} can't be used: {reason}", path.display())]
#[failure(name = "PluginManifestError")]
pub struct ManifestError {
    path: PathBuf,
    reason: String,
}

impl ManifestError {
    pub fn missing(folder: &Path) -> Self {
        let reason = format!("it has no {PLUGIN_MANIFEST}, and a plugin runs as a program of its own");
        Self { path: folder.to_owned(), reason }
    }
}

pub struct ConnectionFields {
    pub credential: Fields,
    pub settings: Fields,
    pub bot_settings: Fields,
    pub bound: Vec<&'static str>,
}

pub struct HookDefinition {
    pub manifest: HookManifest,
    pub partition: Option<Template>,
}

pub struct Definition {
    pub manifest: &'static Manifest,
    pub connection: Option<ConnectionFields>,
    pub kinds: Vec<HostedKind>,
    pub hooks: Vec<HookDefinition>,
    pub open_permissions: OpenPermissions,
    pub simulated: Vec<ToolSpec>,
    pub skills: Option<SkillDirectory>,
    pub migrator: Option<&'static Migrator>,
    pub pages: Option<DashboardAssets>,
}

impl Definition {
    pub async fn read(folder: &Path) -> Result<Option<&'static Self>> {
        let path = folder.join(PLUGIN_MANIFEST);

        if !fs::try_exists(&path).await? {
            return Ok(None);
        }

        let unusable = |reason: String| ManifestError { path: path.clone(), reason };
        let content = fs::read(&path).await.map_err(|error| unusable(error.to_string()))?;
        let content: Value = serde_json::from_slice(&content).map_err(|error| unusable(error.to_string()))?;
        let mut manifest: Manifest = parse(content).map_err(|error| unusable(error.to_string()))?;

        for tool in &mut manifest.tools {
            tool.permission.external_write &= !tool.permission.read_only;
        }

        let skills = folder.join(SKILLS);
        let skills = fs::try_exists(&skills).await?.then(|| SkillDirectory::folder(skills));
        let migrations = folder.join(MIGRATIONS);
        let has_migrations = fs::try_exists(&migrations).await?;

        if manifest.database != has_migrations {
            let reason = format!("a plugin has {MIGRATIONS}/ exactly when it asks for a database");
            return Err(unusable(reason).into());
        }

        let migrator = match has_migrations {
            true => Some(read_migrations(&manifest.name, &migrations).await.map_err(unusable)?),
            false => None,
        };
        let pages = folder.join(PAGES);
        let pages = match fs::try_exists(&pages).await? {
            true => Some(read_pages(&pages).await.map_err(unusable)?),
            false => None,
        };
        let manifest: &'static Manifest = Box::leak(Box::new(manifest));
        let definition = Self { pages, ..Self::new(manifest, skills, migrator).map_err(unusable)? };
        Ok(Some(Box::leak(Box::new(definition))))
    }

    fn new(
        manifest: &'static Manifest,
        skills: Option<SkillDirectory>,
        migrator: Option<&'static Migrator>,
    ) -> Result<Self, String> {
        check_tools(manifest)?;
        check_action(manifest)?;
        check_schedules(manifest)?;
        check_routes(manifest)?;
        check_environment(manifest)?;

        let kinds = declare_events(manifest)?;
        check_chat(manifest, &kinds)?;

        let connection = match &manifest.connection {
            Some(connection) => Some(ConnectionFields {
                credential: Fields::new(&connection.credential)?,
                settings: Fields::new(&connection.settings)?,
                bot_settings: Fields::new(&connection.bot_settings)?,
                bound: connection.credential_bound_fields.iter().map(String::as_str).collect(),
            }),
            None => None,
        };
        let connected = connection.is_some();

        Ok(Self {
            hooks: declare_hooks(manifest, &kinds)?,
            open_permissions: OpenPermissions::new(&manifest.open_permissions)?,
            simulated: manifest.tools.iter().filter_map(simulate).collect(),
            skills: skills.map(|skills| if connected { skills.connected() } else { skills }),
            manifest,
            connection,
            kinds,
            migrator,
            pages: None,
        })
    }

    pub fn name(&self) -> &'static str {
        &self.manifest.name
    }

    pub fn kind(&self, event_type: &str) -> Option<&HostedKind> {
        self.kinds.iter().find(|found| found.kind.name == event_type)
    }

    pub fn tool(&self, name: &str) -> Option<&'static ToolManifest> {
        self.manifest.tools.iter().find(|tool| *tool.permission.name == *name)
    }

    pub fn permissions(&self) -> Vec<ToolPermission> {
        let posting = self.channels().map(|channels| {
            let files = channels.files.as_ref().map(|files| &files.permission);
            [Some(&channels.permission), files].into_iter().flatten()
        });
        let tools = self.manifest.tools.iter().map(|tool| &tool.permission);
        let mut known = HashSet::new();
        let offered = tools.chain(posting.into_iter().flatten());
        offered.filter(|permission| known.insert(permission.name.clone())).cloned().collect()
    }

    pub fn any_hook_wants(&self, event: &Occurrence) -> Result<bool> {
        let mut hooks = self.hooks.iter().filter(|hook| hook.manifest.event == event.name()).peekable();

        if hooks.peek().is_none() {
            return Ok(false);
        }

        let payload = event.payload()?;
        Ok(hooks.any(|hook| hook.wants(&payload)))
    }

    pub fn converses(&self) -> bool {
        self.kinds.iter().any(|declared| declared.kind.is::<dyn Conversational>())
    }

    pub fn is_observed(&self) -> bool {
        let Manifest { subscription_check, related_events, external_delivery, .. } = self.manifest;
        let signals = self.kinds.iter().any(|declared| declared.signal);
        *subscription_check || *related_events || *external_delivery || signals || self.converses()
    }

    pub fn chat(&self) -> Option<&'static ChatManifest> {
        self.manifest.chat.as_ref()
    }

    pub fn channels(&self) -> Option<&'static ChannelsManifest> {
        self.chat()?.channels.as_ref()
    }
}

async fn read_migrations(plugin: &str, folder: &Path) -> Result<&'static Migrator, String> {
    let read = Migrator::new(folder).await.map_err(|error| error.to_string())?;
    let table_name = Cow::Owned(format!("{RECORD}{plugin}"));
    Ok(Box::leak(Box::new(Migrator { migrations: read.migrations, table_name, ..Migrator::DEFAULT })))
}

async fn read_pages(folder: &Path) -> Result<DashboardAssets, String> {
    let unreadable = |error: io::Error| format!("{PAGES}/ can't be read: {error}");
    let mut entries = fs::read_dir(folder).await.map_err(unreadable)?;
    let mut files = BTreeMap::new();
    let mut size = 0;

    while let Some(entry) = entries.next_entry().await.map_err(unreadable)? {
        let path = entry.path();
        let found = fs::metadata(&path).await.map_err(unreadable)?;

        if !found.is_file() {
            continue;
        }

        size += found.len();

        if size > LARGEST_PAGES {
            return Err(format!("{PAGES}/ holds more than {LARGEST_PAGES} bytes"));
        }

        let content = fs::read(&path).await.map_err(unreadable)?;
        files.insert(entry.file_name().to_string_lossy().into_owned(), content);
    }

    if !files.contains_key(PAGES_MANIFEST) {
        return Err(format!("{PAGES}/ has no {PAGES_MANIFEST}"));
    }

    Ok(DashboardAssets::held(Box::leak(Box::new(files))))
}

fn declare_events(manifest: &'static Manifest) -> Result<Vec<HostedKind>, String> {
    let mut known = HashSet::new();

    if let Some(twice) = manifest.events.iter().find(|event| !known.insert(&event.event_type)) {
        return Err(format!("it declares the event {:?} twice", twice.event_type));
    }

    let action = manifest.action.as_ref().and_then(|action| action.receipt.as_deref());
    let chat = manifest.chat.as_ref();
    let posted = chat.and_then(|chat| chat.receipt.as_deref());

    manifest
        .events
        .iter()
        .map(|event| {
            let name = Some(event.event_type.as_str());
            let is_posted = posted == name;

            if let Some(needs) = event.needs.as_ref().filter(|needs| !manifest.environment.contains(needs)) {
                return Err(format!("{}: {needs:?} isn't in environment", event.event_type));
            }

            let role = Role {
                receipt: action == name || is_posted,
                receipt_text: chat.and_then(|chat| chat.receipt_text.as_deref()).filter(|_| is_posted),
            };
            events::declare(&manifest.name, event, &role)
        })
        .collect()
}

fn declare_hooks(manifest: &Manifest, kinds: &[HostedKind]) -> Result<Vec<HookDefinition>, String> {
    let mut known = HashSet::new();
    let mut declared = Vec::new();

    for hook in &manifest.hooks {
        let wrong = |reason: String| Err(format!("the hook {}: {reason}", hook.name));
        let own = kinds.iter().map(|declared| declared.kind);
        let core = inventory::iter::<Registered>().map(|registered| registered.0);
        let core = core.filter(|kind| kind.crate_name == CORE_CRATE);

        if !known.insert(&hook.name) {
            return wrong("it's declared twice".to_owned());
        }

        if DERIVED.contains(&hook.name.as_str()) {
            return wrong("Tanuki uses that name for the plugin's conversations".to_owned());
        }

        let Some(kind) = own.chain(core).find(|kind| kind.name == hook.event) else {
            return wrong(format!("{:?} is neither one of its events nor one of Tanuki's", hook.event));
        };

        let fields = Fields::new(&kind.schema())?;
        let partition = hook.partition.as_deref().map(Template::parse).transpose()?;
        let wanted = hook.when.keys().map(String::as_str);
        let used: Vec<_> = wanted.chain(partition.iter().flat_map(Template::fields)).collect();

        if let Some(missing) = used.into_iter().find(|field| !fields.describes(field)) {
            return wrong(format!("{} has no field {missing:?}", hook.event));
        }

        declared.push(HookDefinition { manifest: hook.clone(), partition });
    }

    Ok(declared)
}

impl HookDefinition {
    pub fn wants(&self, data: &JsonObject) -> bool {
        self.manifest.when.iter().all(|(path, wanted)| {
            let found = template::find(data, path).unwrap_or(&Value::Null);

            match wanted {
                Value::Array(any) => any.contains(found),
                wanted => wanted == found,
            }
        })
    }
}

fn simulate(tool: &'static ToolManifest) -> Option<ToolSpec> {
    let output_schema = tool.result_schema.clone()?;
    Some(ToolSpec { output_schema, ..specify(tool, "", Value::Bool(true)) })
}

pub fn specify(tool: &'static ToolManifest, described: &str, input_schema: Value) -> ToolSpec {
    let permission = &tool.permission;
    let description = if permission.description.is_empty() { described } else { &permission.description };

    ToolSpec {
        name: permission.name.as_str(),
        previous_name: None,
        description: description.to_owned(),
        scope: ToolScope::Always,
        level: permission.level,
        external_write: permission.external_write,
        read_only: permission.read_only,
        confirm: permission.confirm,
        opt_in: false,
        requires_workspace: tool.requires_workspace,
        input_schema,
        output_schema: tool.result_schema.clone().unwrap_or(Value::Bool(true)),
    }
}

fn check_tools(manifest: &Manifest) -> Result<(), String> {
    for tool in &manifest.tools {
        let name = tool.permission.name.as_str();

        if let Some(server) = &tool.permission.server {
            if !name.starts_with(&format!("{server}_")) {
                return Err(format!("{name:?} comes from {server:?}, so its name starts with {server}_"));
            }

            if tool.requires_workspace || tool.resolves || tool.result_schema.is_some() {
                return Err(format!("{name:?} comes from {server:?}, so it's only a permission"));
            }
        }

        if let Some(schema) = &tool.result_schema {
            jsonschema::validator_for(schema).map_err(|error| format!("{name}: {error}"))?;
        }
    }

    Ok(())
}

fn check_action(manifest: &Manifest) -> Result<(), String> {
    let Some(action) = &manifest.action else {
        return Ok(());
    };

    if manifest.connection.is_none() {
        return Err("an action needs a connection".to_owned());
    }

    if manifest.chat.as_ref().is_some_and(|chat| chat.channels.is_some()) {
        return Err("workflows deliver through its channels, so it can't have an action too".to_owned());
    }

    let mut own = manifest.tools.iter().map(|tool| &tool.permission);

    if !own.any(|tool| *tool.name == *action.tool && tool.server.is_none()) {
        return Err(format!("the action uses {:?}, which isn't one of the plugin's own tools", action.tool));
    }

    if let Some(receipt) = &action.receipt
        && !manifest.events.iter().any(|event| event.event_type == *receipt)
    {
        return Err(format!("the action's receipt {receipt:?} isn't one of the plugin's events"));
    }

    Ok(())
}

fn check_chat(manifest: &Manifest, kinds: &[HostedKind]) -> Result<(), String> {
    let conversational: Vec<_> =
        kinds.iter().map(|declared| declared.kind).filter(|kind| kind.is::<dyn Conversational>()).collect();
    let Some(chat) = &manifest.chat else {
        return Ok(());
    };

    if !conversational.iter().any(|kind| kind.name == chat.origin) {
        return Err(format!("chat needs {:?} as one of its conversational events", chat.origin));
    }

    if let Some(receipt) = &chat.receipt
        && !kinds.iter().any(|declared| declared.kind.name == receipt)
    {
        return Err(format!("the chat's receipt {receipt:?} isn't one of the plugin's events"));
    }

    Ok(())
}

fn check_schedules(manifest: &Manifest) -> Result<(), String> {
    let prefix = format!("{}.", manifest.name.as_str());

    match manifest.schedules.iter().find(|schedule| !schedule.name.starts_with(&prefix)) {
        Some(schedule) => Err(format!("the schedule {:?} must start with {prefix}", schedule.name)),
        None => Ok(()),
    }
}

fn check_routes(manifest: &Manifest) -> Result<(), String> {
    let mut known = HashSet::new();

    for route in &manifest.routes {
        let RouteManifest { method, path, access, .. } = route;
        let names_bot = path.split('/').any(|part| part == "{name}");
        let needs_bot = [RouteAccess::UsableBot, RouteAccess::EditableBot, RouteAccess::OwnedBot];

        if method.parse::<Method>().is_err() || !METHODS.contains(&method.as_str()) {
            return Err(format!("{method} {path}: the method must be one of {}", METHODS.join(", ")));
        }

        if !web::is_path(path) {
            return Err(format!("{method} {path}: this path can't be served"));
        }

        if !known.insert((method, web::shape(path))) {
            return Err(format!("{method} {path} is declared twice"));
        }

        if access.contains(&RouteAccess::Public) && access.len() > 1 {
            return Err(format!("{method} {path}: a public route has no other access"));
        }

        if access.iter().any(|access| needs_bot.contains(access)) && !names_bot {
            return Err(format!("{method} {path}: its access needs a bot as {{name}} in the path"));
        }
    }

    Ok(())
}

fn check_environment(manifest: &Manifest) -> Result<(), String> {
    let prefix = format!("TANUKI_{}_", manifest.name.to_uppercase());
    let refused = |variable: &&String| !variable.starts_with(&prefix) || SECRETS.contains(&variable.as_str());

    match manifest.environment.iter().find(refused) {
        Some(variable) => Err(format!("it can read variables that start with {prefix}, not {variable:?}")),
        None => Ok(()),
    }
}
