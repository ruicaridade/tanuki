mod archive;
mod errors;
mod events;
mod github;
mod models;
mod queries;
mod routes;
mod schema;
mod service;

use tanuki::hooks::Owner;
use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;
use tanuki::schema::skill::{SkillGroup, SkillScope, SkillSummary};
use tanuki::skills::SkillLibrary;

use crate::events::PackageRefreshRequested;
use crate::github::GithubSource;
use crate::queries::{EnabledFile, EnabledSkill};
use crate::service::PackageService;

const REFRESH: &str = "skill_packages.refresh";

static MIGRATIONS: Migrator = sqlx::migrate!();

#[plugin("skill_packages", built_in, roles(DashboardRoutes, SkillProvider))]
#[derive(Default)]
pub struct SkillPackages;

#[async_trait]
impl Plugin for SkillPackages {
    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn schedules(&self) -> Vec<Schedule> {
        vec![Schedule::new(REFRESH, "0 17 * * * *")]
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(Arc::new(GithubSource::new()?));
        Ok(())
    }

    async fn turn(&self, scope: &Scope, _context: &ToolContext) -> Result<PluginTurn> {
        let files = queries::list_enabled_files(scope.db()).await?;
        let mut turn = PluginTurn::default();

        if !files.is_empty() {
            let located = |file: EnabledFile| (format!("{}/{}", file.skill, file.path), file.content.into());
            turn.skills.push(SkillLibrary::new(files.into_iter().map(located).collect()));
        }

        Ok(turn)
    }
}

impl DashboardRoutes for SkillPackages {
    fn dashboard_routes(&self) -> OpenApiRouter {
        OpenApiRouter::new().nest("/skill_packages", routes::router())
    }
}

#[async_trait]
impl SkillProvider for SkillPackages {
    async fn skill_groups(&self, scope: &Scope, _bot: &Bot) -> Result<Vec<SkillGroup>> {
        let skills = queries::list_enabled_skills(scope.db()).await?;
        let packages = skills.chunk_by(|left, right| left.package == right.package);
        Ok(packages.map(|skills| self.group(skills)).collect())
    }
}

impl SkillPackages {
    fn group(&self, skills: &[EnabledSkill]) -> SkillGroup {
        let title = skills.first().and_then(|skill| skill.package.clone());
        let summary = |skill: &EnabledSkill| SkillSummary {
            name: skill.name.clone(),
            description: skill.description.clone(),
        };

        SkillGroup {
            plugin: Some(self.name().to_owned()),
            title: title.or_else(|| Some("Installed skills".to_owned())),
            scope: SkillScope::All,
            skills: skills.iter().map(summary).collect(),
        }
    }
}

#[hooks]
impl SkillPackages {
    #[hook(when = |event| event.name == REFRESH)]
    async fn refresh_packages(&self, _event: On<ScheduleFired>, packages: Dep<PackageService>) -> Result {
        packages.refresh_all().await
    }

    #[hook(partition = |request| request.package_id.to_string())]
    async fn synchronize(
        &self,
        request: On<PackageRefreshRequested>,
        context: HookContext,
        packages: Dep<PackageService>,
    ) -> Result {
        packages.synchronize(&request, context.final_attempt).await
    }
}
