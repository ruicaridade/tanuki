mod client;
mod errors;
mod issues;
mod labels;
mod schema;
mod wire;

use std::sync::LazyLock;

use minijinja::syntax::SyntaxConfig;
use minijinja::{Environment, UndefinedBehavior, context};
use regex::Regex;
use serde_json::{Value, json};
use tanuki_plugin::protocol::{
    ConnectionCheck, DeliveryAnswer, DeliveryRequest, OfferedServer, PluginContext, TokenRequest, TurnOffer,
};
use tanuki_plugin::{Plugin, Refusal, Result, Tool, ToolAnswer, ToolCall, async_trait, parse, tool};

use crate::client::{LinearApp, LinearClient};
use crate::errors::LinearError;
use crate::issues::LinearIssues;
use crate::schema::{Assignment, CommentCreate, IssueCreate, IssuePatch, LinearCredential, LinearSettings};

pub use crate::client::Endpoints;

const NAME: &str = "linear";
const CREATE: &str = "create_linear_issue";
const UPDATE: &str = "update_linear_issue";
const COMMENT: &str = "comment_on_linear_issue";
const READ_PREFIXES: [&str; 4] = ["get_", "list_", "search_", "extract_"];
const CONNECTED: &str = "linear";
const UNAVAILABLE: &str = "unavailable";

static IDENTIFIER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^([A-Z0-9_]{1,10})-[1-9][0-9]*$").expect("a valid pattern"));
static PROMPTS: LazyLock<Environment> = LazyLock::new(|| {
    let mut prompts = Environment::new();
    let syntax = SyntaxConfig::builder().trim_blocks(true).lstrip_blocks(true).build();
    prompts.set_syntax(syntax.expect("a valid syntax"));
    prompts.set_undefined_behavior(UndefinedBehavior::Strict);

    for (name, template) in [
        (CONNECTED, include_str!("../prompts/linear.md.j2")),
        (UNAVAILABLE, include_str!("../prompts/unavailable.md.j2")),
    ] {
        prompts.add_template(name, template).expect("a valid template");
    }

    prompts
});

#[derive(Default)]
pub struct Linear {
    client: LinearClient,
}

impl Linear {
    pub fn at(endpoints: Endpoints) -> Self {
        Self { client: LinearClient::new(endpoints) }
    }
}

#[async_trait]
impl Plugin for Linear {
    fn tools(&self) -> Vec<Tool> {
        vec![
            tool::<IssueCreate>(
                CREATE,
                "Create a Linear issue in a team, posted as you. Returns its identifier and URL.",
            ),
            tool::<IssuePatch>(
                UPDATE,
                "Change a Linear issue's title, description, state, assignee, priority or labels. \
                Only the fields you pass change.",
            ),
            tool::<CommentCreate>(
                COMMENT,
                "Comment on a Linear issue, posted as you. Returns the comment's URL.",
            ),
        ]
    }

    async fn turn(&self, context: PluginContext) -> Result<TurnOffer> {
        let assignment = Assignment::read(&context)?;

        if let Some(other) = assignment.sharing_app() {
            let reason = LinearError::SharedApp { connection: other.to_owned() }.to_string();
            return Ok(TurnOffer {
                instructions: Some(render(UNAVAILABLE, context! { reason })?),
                tools: Some(Vec::new()),
                servers: Vec::new(),
            });
        }

        let writable = assignment.writable();
        let shared_with: Vec<_> = assignment.shared_with().into_iter().map(str::to_owned).collect();
        let instructions = render(
            CONNECTED,
            context! {
                writable,
                teams => &assignment.bot_settings.teams,
                shared_with => shared_with,
            },
        )?;

        Ok(TurnOffer {
            instructions: Some(instructions),
            tools: (!writable).then(Vec::new),
            servers: vec![OfferedServer {
                name: NAME.to_owned(),
                url: self.client.endpoints.mcp.clone(),
                read_prefixes: READ_PREFIXES.map(str::to_owned).into(),
            }],
        })
    }

    async fn call(&self, call: ToolCall) -> Result<ToolAnswer> {
        let assignment = Assignment::read(&call.context)?;

        if !assignment.writable() {
            return Err(LinearError::ReadOnly.into());
        }

        let operation_id = call.context.operation_id;
        let issues = LinearIssues::new(&self.client, assignment, &call.context.bot);

        match call.name.as_str() {
            CREATE => {
                let issue = issues.create(call.read()?, operation_id).await?;
                Ok(ToolAnswer::new(&issue)?.event("linear.issue.created", issue.event()))
            }
            UPDATE => {
                let changes: IssuePatch = call.read()?;
                let fields = changes.changed();
                let issue = issues.update(changes).await?;
                let answer = ToolAnswer::new(&issue)?;

                if fields.is_empty() {
                    return Ok(answer);
                }

                let mut updated = issue.event();
                updated["fields"] = fields.into();
                Ok(answer.event("linear.issue.updated", updated))
            }
            COMMENT => {
                let comment = issues.comment(call.read()?, operation_id).await?;
                let created = json!({ "comment_id": comment.id, "issue": comment.issue, "url": comment.url });
                Ok(ToolAnswer::new(&comment)?.event("linear.comment.created", created))
            }
            name => Err(Refusal::refused(format!("no tool is named {name:?}"))),
        }
    }

    async fn check(&self, connection: ConnectionCheck) -> Result {
        let credential: LinearCredential = parse(Value::Object(connection.credential))?;
        let settings: LinearSettings = parse(Value::Object(connection.settings))?;
        let app = LinearApp::to_check(credential, settings);

        LinearClient::new(self.client.endpoints.clone()).token(&app).await?;
        Ok(())
    }

    async fn token(&self, request: TokenRequest) -> Result<Option<String>> {
        let app = LinearApp::of(&Assignment::read(&request.context)?);

        if let Some(refused) = request.refused {
            self.client.forget(&app, &refused.into()).await;
        }

        Ok(Some(self.client.token(&app).await?))
    }

    async fn deliver(&self, delivery: DeliveryRequest) -> Result<DeliveryAnswer> {
        let assignment = Assignment::planned(&delivery.context)?;
        let issue = linked_issue(&delivery.target).unwrap_or(&delivery.target).to_uppercase();
        let team = IDENTIFIER.captures(&issue).map(|found| found[1].to_owned());

        if !team.is_some_and(|team| assignment.writable() && assignment.allows(&team)) {
            return Ok(DeliveryAnswer::default());
        }

        let arguments = json!({ "issue": issue, "body": delivery.text });
        let accepted = parse::<CommentCreate>(arguments.clone()).is_ok();
        Ok(DeliveryAnswer { arguments: arguments.as_object().filter(|_| accepted).cloned() })
    }
}

fn render(name: &str, values: minijinja::Value) -> Result<String> {
    let rendered = PROMPTS.get_template(name).and_then(|template| template.render(values));
    Ok(rendered.map_err(Refusal::permanent)?.trim().to_owned())
}

fn linked_issue(target: &str) -> Option<&str> {
    let (workspace, issue) = target.strip_prefix("https://linear.app/")?.split_once("/issue/")?;
    (!workspace.contains('/')).then(|| issue.split(['/', '?', '#']).next())?
}
