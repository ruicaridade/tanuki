use std::sync::Arc;

use tanuki_protocol::Assignment;
use tanuki_provider::ChatModel;

use super::delegate::DelegateTask;
use super::files::file_tools;
use super::plan::WritePlan;
use super::shell::Shell;
use super::web::WebFetch;
use super::{SkillLibrary, Tool, Toolbox};
use crate::computer::Computer;
use crate::harness::agent::Agent;
use crate::harness::error::AgentError;
use crate::harness::journal::Journal;
use crate::harness::ledger::Ledger;

const DEEPEST: usize = 2;

pub struct Kit {
    pub job: Assignment,
    pub model: ChatModel,
    pub instructions: String,
    pub ledger: Arc<Ledger>,
    pub managed: Vec<Arc<dyn Tool>>,
    pub computer: Option<Arc<Computer>>,
    pub skills: SkillLibrary,
}

impl Kit {
    pub fn agent(self: &Arc<Self>, depth: usize, journal: Option<Journal>) -> Result<Agent, AgentError> {
        let tools = if self.job.isolated { Vec::new() } else { self.tools(depth)? };

        Ok(Agent {
            model: self.model.clone(),
            instructions: self.instructions.clone(),
            toolbox: Toolbox::new(&self.managed, &tools)?,
            ledger: Arc::clone(&self.ledger),
            journal,
        })
    }

    fn tools(self: &Arc<Self>, depth: usize) -> Result<Vec<Arc<dyn Tool>>, AgentError> {
        let has = |tool: &str| self.job.builtin_tools.contains(tool);
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();

        if let Some(computer) = &self.computer {
            tools.extend(file_tools(computer, has));
            if has("shell") {
                tools.push(Arc::new(Shell(computer.clone())));
            }
        }
        if has("web_fetch") {
            tools.push(Arc::new(WebFetch::new()?));
        }
        if has("todo_write") {
            tools.push(Arc::new(WritePlan));
        }
        if has("subagent") && depth < DEEPEST {
            tools.push(Arc::new(DelegateTask { kit: Arc::clone(self), depth: depth + 1 }));
        }
        if !self.skills.is_empty() {
            tools.push(Arc::new(self.skills.clone()));
        }

        Ok(tools)
    }
}
