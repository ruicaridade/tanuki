use std::sync::Arc;

use rig_core::tool::DynamicTool;
use tanuki_protocol::Assignment;

use super::delegate::DelegateTask;
use super::plan::WritePlan;
use super::web::WebFetch;
use super::{Managed, SkillLibrary, Toolbox, dynamic};
use crate::harnesses::pydantic_ai::agent::Agent;
use crate::harnesses::pydantic_ai::error::AgentError;
use crate::harnesses::pydantic_ai::journal::Journal;
use crate::harnesses::pydantic_ai::ledger::Ledger;
use crate::models::ChatModel;
use crate::workspaces::{Workspace, workspace_tools};

const DEEPEST: usize = 2;

pub struct Kit {
    pub job: Assignment,
    pub model: ChatModel,
    pub instructions: String,
    pub ledger: Arc<Ledger>,
    pub managed: Option<Arc<Managed>>,
    pub workspace: Option<Arc<dyn Workspace>>,
    pub skills: SkillLibrary,
}

impl Kit {
    pub fn agent(self: &Arc<Self>, depth: usize, journal: Option<Journal>) -> Result<Agent, AgentError> {
        let tools = if self.job.isolated {
            Vec::new()
        } else {
            self.tools(depth)?
        };

        Ok(Agent {
            model: self.model.clone(),
            instructions: self.instructions.clone(),
            toolbox: Toolbox::new(self.managed.clone(), tools)?,
            ledger: Arc::clone(&self.ledger),
            journal,
        })
    }

    fn tools(self: &Arc<Self>, depth: usize) -> Result<Vec<DynamicTool>, AgentError> {
        let has = |tool: &str| self.job.builtin_tools.contains(tool);
        let mut tools = Vec::new();

        if let Some(workspace) = &self.workspace {
            tools.extend(workspace_tools(workspace.as_ref(), &self.job.builtin_tools));
        }
        if has("web_fetch") {
            tools.push(dynamic(WebFetch::new().map_err(Box::new)?));
        }
        if has("todo_write") {
            tools.push(dynamic(WritePlan));
        }
        if has("subagent") && depth < DEEPEST {
            tools.push(dynamic(DelegateTask {
                kit: Arc::clone(self),
                depth: depth + 1,
            }));
        }
        if !self.skills.is_empty() {
            tools.push(dynamic(self.skills.clone()));
        }

        Ok(tools)
    }
}
