use garde::Validate;
use schemars::JsonSchema;
use secrecy::SecretString;
use serde::Deserialize;
use serde_with::rust::double_option;
use tanuki::prelude::*;
use tanuki::schema::text::text;
use tanuki::secrets::Password;

const TEAM: &str = "A Linear team key, as ENG";
const ISSUE: &str = "The issue's identifier, as ENG-123";

text!(pub TeamKey(1..=10, uppercase) matching r"^[A-Za-z0-9_]+$");
text!(pub IssueReference(1..=64));
text!(pub Title(1..=255));
text!(pub Description(0..=100000));
text!(pub CommentBody(1..=100000));
text!(pub Email(3..=320, trim));
text!(pub StateName(1..=80, trim));
text!(pub LabelName(1..=161));

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct LinearCredential {
    #[schemars(with = "Password", description = "The Linear OAuth app's client secret")]
    pub client_secret: SecretString,
}

#[schema]
pub struct LinearSettings {
    #[garde(length(min = 1))]
    #[schemars(description = "The Linear OAuth app's client ID. Each connection needs its own app: \
        Linear revokes an app's tokens when they're requested with different scopes, and a connection \
        that shares one is unavailable")]
    pub client_id: String,
    #[serde(default = "yes")]
    #[schemars(description = "Only read Linear; turn off to let bots create and update issues and comment")]
    pub read_only: bool,
}

#[schema]
pub struct LinearBotSettings {
    #[schemars(description = "Team keys this bot may write to; omit to allow every team the app can reach")]
    pub teams: Option<Vec<TeamKey>>,
}

#[schema]
pub enum Priority {
    None,
    Urgent,
    High,
    Medium,
    Low,
}

#[schema]
pub struct IssueCreate {
    #[schemars(description = TEAM)]
    pub team: TeamKey,
    pub title: Title,
    #[schemars(description = "Markdown")]
    pub description: Option<Description>,
    pub priority: Option<Priority>,
    pub assignee_email: Option<Email>,
    #[schemars(description = "Workflow state name, as Todo")]
    pub state: Option<StateName>,
    #[serde(default)]
    #[garde(length(max = 20))]
    #[schemars(description = "Label names; write Group/Label for a label in a group whose name \
        another label shares")]
    pub labels: Vec<LabelName>,
}

#[schema]
pub struct IssuePatch {
    #[schemars(description = ISSUE)]
    pub issue: IssueReference,
    pub title: Option<Title>,
    #[schemars(description = "Markdown; replaces the description")]
    pub description: Option<Description>,
    pub priority: Option<Priority>,
    #[serde(
        default,
        deserialize_with = "double_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(description = "Pass null to unassign the issue")]
    pub assignee_email: Option<Option<Email>>,
    #[schemars(description = "Workflow state name, as Done")]
    pub state: Option<StateName>,
    #[garde(length(max = 20))]
    #[schemars(description = "Label names; write Group/Label for a label in a group whose name \
        another label shares; replaces every label")]
    pub labels: Option<Vec<LabelName>>,
}

impl IssuePatch {
    pub fn changed(&self) -> Vec<String> {
        let fields = [
            ("assignee_email", self.assignee_email.is_some()),
            ("description", self.description.is_some()),
            ("labels", self.labels.is_some()),
            ("priority", self.priority.is_some()),
            ("state", self.state.is_some()),
            ("title", self.title.is_some()),
        ];

        fields.into_iter().filter(|(_, changed)| *changed).map(|(name, _)| name.to_owned()).collect()
    }
}

#[schema]
pub struct CommentCreate {
    #[schemars(description = ISSUE)]
    pub issue: IssueReference,
    #[schemars(description = "Markdown")]
    pub body: CommentBody,
}

#[schema]
pub struct IssueDetail {
    pub id: String,
    pub identifier: String,
    pub title: String,
    pub url: String,
    pub team: String,
}

#[schema]
pub struct CommentDetail {
    pub id: String,
    pub url: String,
    pub issue: String,
}

fn yes() -> bool {
    true
}
