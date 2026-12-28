use indexmap::IndexMap;
use tanuki::prelude::*;
use tanuki::schema::bot::BotListItem;
use tanuki::schema::identity::UserDetail;
use tanuki::text;

text!(pub PluginName(1..=100) matching r"^[a-zA-Z0-9_-]+$");
text!(pub AssetName(1..=255) matching r"^[a-zA-Z0-9_-][a-zA-Z0-9_.-]*$");
text!(pub ScriptName(1..=255) matching r"^[a-zA-Z0-9_-][a-zA-Z0-9_.-]*\.js$");
text!(pub BundleFile(1..=255) matching r"^[a-zA-Z0-9_-][a-zA-Z0-9_.-]*\.(js|css|woff2|png|webp)$");

#[schema]
pub struct ExtensionManifest {
    #[garde(range(min = 1, max = 1))]
    pub sdk: u32,
    pub entry: ScriptName,
    pub files: Vec<BundleFile>,
}

#[schema]
pub struct ExtensionDetail {
    pub name: String,
    pub sdk: u32,
    pub entry: String,
    pub styles: Vec<String>,
}

#[schema]
pub struct AvatarLayerDetail {
    pub name: String,
    pub options: IndexMap<String, String>,
}

#[schema]
pub struct DashboardBot {
    #[serde(flatten)]
    pub bot: BotListItem,
    pub id: Uuid,
    pub level: BotAccessLevel,
    pub builtin: bool,
    pub portrait: String,
    pub connections: Vec<String>,
}

#[schema]
pub struct ModelOption {
    pub id: String,
    pub worker_runtime: Option<String>,
    pub name: String,
    pub thinking: Vec<ThinkingLevel>,
    pub default_thinking: Option<ThinkingLevel>,
}

#[schema]
pub struct SignInDetail {
    pub sign_in_path: Option<String>,
}

#[schema]
pub struct WorkspaceDetail {
    pub extensions: Vec<ExtensionDetail>,
    pub logout_path: Option<String>,
    pub user: UserDetail,
    pub bots: Vec<DashboardBot>,
    pub models: Vec<ModelOption>,
    pub default_model: Option<String>,
    pub tools: Vec<String>,
    pub plugins: Vec<String>,
}

#[schema]
#[serde(untagged)]
pub enum Workspace {
    SignedIn(Box<WorkspaceDetail>),
    SignedOut(SignInDetail),
}
