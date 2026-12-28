use std::convert::Infallible;
use std::time::Duration;

use futures::future::join_all;
use reqwest::redirect::Policy;
use reqwest::{Client, Url};
use serde::Serialize;
use tanuki::prelude::*;
use tanuki::scope::Container;
use tanuki::settings::Settings;
use tanuki::tokens::Refreshed;
use tanuki::tracing::{info, warn};
use tokio::time::timeout;

use crate::additions::Additions;
use crate::services::health::{CheckFailure, CheckName, HealthCheck, HealthService};

const CHECK_LIMIT: Duration = Duration::from_secs(3);
const KEPT_FOR: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Serialize)]
pub struct PartDetail {
    #[serde(flatten)]
    part: Part,
    #[serde(flatten)]
    health: PartHealth,
}

pub struct SystemService {
    host: PluginHost,
    checked: Refreshed<Vec<PartDetail>, Infallible>,
}

struct Database;

struct PluginHost(Option<(Client, Url)>);

impl SystemService {
    pub fn new(settings: &Settings) -> Result<Self> {
        Ok(Self { host: PluginHost::new(settings)?, checked: Refreshed::new(KEPT_FOR) })
    }

    pub async fn inspect(&self, context: &Context, additions: &Additions) -> Vec<PartDetail> {
        let Ok(parts) = self.checked.get(KEPT_FOR, async { Ok(self.check(context, additions).await) }).await;
        parts
    }

    async fn check(&self, context: &Context, additions: &Additions) -> Vec<PartDetail> {
        let core: [&dyn HealthSource; 2] = [&Database, &self.host];
        let offered = context.registry.plugins().iter().filter_map(|plugin| plugin.health_source());
        let checks = core.into_iter().chain(offered).map(|source| check(source, &context.container));

        let mut parts = join_all(checks).await;
        parts.extend(left_out(context, additions));
        parts.extend(not_set_up(context));
        parts
    }
}

async fn check(source: &dyn HealthSource, container: &Arc<Container>) -> PartDetail {
    let part = source.part();
    let scope = Scope::open(container.clone(), None);

    let health = match timeout(CHECK_LIMIT, source.health(&scope)).await {
        Ok(Ok(health)) => health,
        Ok(Err(error)) => {
            warn!(?part, ?error, "a part of Tanuki couldn't be checked");
            PartHealth::not_working("The check failed.", "Look at Tanuki's logs.")
        }
        Err(_) => {
            info!(?part, "a part of Tanuki didn't answer its check in time");
            PartHealth::not_working(
                "It didn't answer in time.",
                "Check that it's running and not overloaded.",
            )
        }
    };

    PartDetail { part, health }
}

fn left_out(context: &Context, additions: &Additions) -> Vec<PartDetail> {
    let servers = additions.chosen.mcp_servers.iter().map(|server| &*server.name);
    let chosen = additions.chosen.plugins.iter().map(String::as_str).chain(servers);
    let missing = chosen.filter(|name| context.registry.find(name).is_none());

    missing
        .map(|name| PartDetail {
            part: Part::named(PartKind::Plugin, name),
            health: PartHealth::not_working("Tanuki started without it.", "Open General to see why."),
        })
        .collect()
}

fn not_set_up(context: &Context) -> Vec<PartDetail> {
    let registry = &context.registry;
    let wanted = [
        (PartKind::Worker, registry.runtimes().next().is_some(), "Connect a worker to give bots models."),
        (PartKind::Computers, registry.computers().is_some(), "Connect an adapter to give bots computers."),
        (PartKind::SignIn, registry.identity_sources().next().is_some(), "Connect a sign-in provider."),
    ];

    wanted
        .into_iter()
        .filter(|(_, present, _)| !present)
        .map(|(kind, _, next_step)| PartDetail {
            part: Part::only(kind),
            health: PartHealth::not_set_up(next_step),
        })
        .collect()
}

#[async_trait]
impl HealthSource for Database {
    fn part(&self) -> Part {
        Part::only(PartKind::Database)
    }

    async fn health(&self, scope: &Scope) -> Result<PartHealth> {
        let report = scope.get::<HealthService>().await?.check_startup().await;
        let failed = report.checks.iter().find_map(|check| Some((check, check.failure?)));
        Ok(failed.map_or_else(PartHealth::working, |(check, failure)| describe(check, failure)))
    }
}

fn describe(check: &HealthCheck, failure: CheckFailure) -> PartHealth {
    match (check.name, failure) {
        (_, CheckFailure::Outdated) => {
            PartHealth::not_working("Its migrations don't match this version.", "Run `tanuki migrate`.")
        }
        (_, CheckFailure::Timeout) => {
            PartHealth::not_working("It answers too slowly.", "Check the load on the database server.")
        }
        (CheckName::Database, CheckFailure::Unavailable) => {
            PartHealth::not_working("It isn't answering.", "Check that the database server is running.")
        }
        (CheckName::Migrations, CheckFailure::Unavailable) => {
            PartHealth::not_working("Its migrations can't be read.", "Look at Tanuki's logs.")
        }
    }
}

impl PluginHost {
    fn new(settings: &Settings) -> Result<Self> {
        let (Some(url), Some(_)) = (&settings.plugin_host_url, &settings.plugin_host_token) else {
            return Ok(Self(None));
        };

        let client = Client::builder().redirect(Policy::none()).no_proxy().build()?;
        let url = format!("{}/livez", url.as_str().trim_end_matches('/')).parse()?;
        Ok(Self(Some((client, url))))
    }
}

#[async_trait]
impl HealthSource for PluginHost {
    fn part(&self) -> Part {
        Part::only(PartKind::PluginHost)
    }

    async fn health(&self, _scope: &Scope) -> Result<PartHealth> {
        let Some((client, url)) = &self.0 else {
            return Ok(PartHealth::not_set_up("Set its address and token to use plugins."));
        };

        Ok(match client.get(url.clone()).send().await {
            Ok(answer) if answer.status().is_success() => PartHealth::working(),
            Ok(_) => PartHealth::not_working(
                "Something else answers at its address.",
                "Check TANUKI_PLUGIN_HOST_URL.",
            ),
            Err(_) => PartHealth::not_working("It isn't answering.", "Start it, then check its logs."),
        })
    }
}
