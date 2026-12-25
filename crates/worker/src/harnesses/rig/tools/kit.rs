use std::sync::Arc;

use rig_agent::tool::ToolSet;
use tanuki_protocol::Assignment;

use super::delegate::DelegateTask;
use super::files::file_tools;
use super::plan::WritePlan;
use super::shell::Shell;
use super::web::WebFetch;
use super::{SkillLibrary, Toolbox};
use crate::computer::Computer;
use crate::harnesses::rig::agent::Agent;
use crate::harnesses::rig::error::AgentError;
use crate::harnesses::rig::journal::Journal;
use crate::harnesses::rig::ledger::Ledger;
use crate::models::ChatModel;

const DEEPEST: usize = 2;

pub struct Kit {
    pub job: Assignment,
    pub model: ChatModel,
    pub instructions: String,
    pub ledger: Arc<Ledger>,
    pub managed: ToolSet,
    pub computer: Option<Arc<Computer>>,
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
        let mut tools = ToolSet::default();

        if let Some(computer) = &self.computer {
            tools.add_tools(file_tools(computer, has));
            if has("shell") {
                tools.add_tool(Shell(computer.clone()));
            }
        }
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
