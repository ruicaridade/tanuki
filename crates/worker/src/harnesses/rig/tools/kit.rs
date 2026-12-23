use std::sync::Arc;

use rig_agent::tool::ToolSet;
use tanuki_protocol::Assignment;

use super::delegate::DelegateTask;
use super::plan::WritePlan;
use super::web::WebFetch;
use super::{SkillLibrary, Toolbox};
use crate::harnesses::rig::agent::Agent;
use crate::harnesses::rig::error::AgentError;
use crate::harnesses::rig::journal::Journal;
use crate::harnesses::rig::ledger::Ledger;
use crate::models::ChatModel;
use crate::workspaces::{Workspace, workspace_tools};

const DEEPEST: usize = 2;

pub struct Kit {
    pub job: Assignment,
    pub model: ChatModel,
    pub instructions: String,
    pub ledger: Arc<Ledger>,
    pub managed: ToolSet,
    pub workspace: Option<Arc<dyn Workspace>>,
    pub skills: SkillLibrary,
}

impl Kit {
    pub fn agent(self: &Arc<Self>, depth: usize, journal: Option<Journal>) -> Result<Agent, AgentError> {
        let tools = if self.job.isolated { ToolSet::default() } else { self.tools(depth)? };

        Ok(Agent {
            model: self.model.clone(),
            instructions: self.instructions.clone(),
            toolbox: Toolbox::new(&self.managed, &tools)?,
            ledger: Arc::clone(&self.ledger),
            journal,
        })
    }

    fn tools(self: &Arc<Self>, depth: usize) -> Result<ToolSet, AgentError> {
        let has = |tool: &str| self.job.builtin_tools.contains(tool);
        let mut tools = match &self.workspace {
            Some(workspace) => workspace_tools(workspace.as_ref(), &self.job.builtin_tools),
            None => ToolSet::default(),
        };

        if has("web_fetch") {
            tools.add_tool(WebFetch::new().map_err(Box::new)?);
        }
        if has("todo_write") {
            tools.add_tool(WritePlan);
        }
        if has("subagent") && depth < DEEPEST {
            tools.add_tool(DelegateTask { kit: Arc::clone(self), depth: depth + 1 });
        }
        if !self.skills.is_empty() {
            tools.add_tool(self.skills.clone());
        }

        Ok(tools)
    }
}
