use tanuki::prelude::*;
use tanuki::protocol::ProgramState;

use crate::hosted::HostedPlugin;
use crate::hosted::host::ProgramProblem;
use crate::queries::listener as queries;

#[async_trait]
impl HealthSource for HostedPlugin {
    fn part(&self) -> Part {
        Part::named(PartKind::Plugin, self.label())
    }

    async fn health(&self, scope: &Scope) -> Result<PartHealth> {
        Ok(match self.program.state().await {
            Ok(ProgramState::Running | ProgramState::Stopped) if self.definition.manifest.listens => {
                self.listening(scope.db()).await?
            }
            Ok(ProgramState::Running) => PartHealth::working(),
            Ok(ProgramState::Starting) => PartHealth::resting("Starting"),
            Ok(ProgramState::Stopped) => PartHealth::resting("Starts when needed"),
            Ok(ProgramState::Failed) => PartHealth::not_working(
                "It stopped or couldn't start.",
                "Check its settings and the plugin host's logs.",
            ),
            Err(ProgramProblem::Unreachable) => {
                PartHealth::not_working("The plugin host isn't answering.", "Fix the plugin host first.")
            }
            Err(ProgramProblem::Refused) => PartHealth::not_working(
                "The plugin host refuses Tanuki's token.",
                "Set the same TANUKI_PLUGIN_HOST_TOKEN for both.",
            ),
            Err(ProgramProblem::Missing) => PartHealth::not_working(
                "The plugin host doesn't have it.",
                "Give the plugin host the same version and folder as Tanuki.",
            ),
            Err(ProgramProblem::Unreadable) => PartHealth::not_working(
                "The plugin host's answer can't be read.",
                "Run the plugin host in the same version as Tanuki.",
            ),
        })
    }
}

impl HostedPlugin {
    async fn listening(&self, db: &Db) -> Result<PartHealth> {
        let listener = queries::find_listener(db, self.label()).await?;

        Ok(match listener.and_then(|listener| listener.connected_at) {
            Some(connected_at) => PartHealth::working().since(connected_at),
            None => PartHealth::not_working(
                "It isn't connected, so no new messages or events reach Tanuki.",
                "Check its settings and Tanuki's logs.",
            ),
        })
    }
}
