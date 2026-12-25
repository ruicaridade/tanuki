use tanuki::prelude::*;

use crate::access::Access;
use crate::isolation::Choice;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Bot,
    Code,
}

pub struct Machine {
    pub name: String,
    pub purpose: Purpose,
    pub choice: Choice,
    pub offline: bool,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MachineState {
    Missing,
    Starting { reason: Option<String> },
    Running { address: String },
    Ended { reason: String },
}

#[async_trait]
pub trait Host: Send + Sync {
    async fn choices(&self) -> Result<Vec<Choice>>;

    async fn start(&self, machine: &Machine) -> Result;

    async fn state(&self, name: &str) -> Result<MachineState>;

    async fn stop(&self, name: &str) -> Result;

    async fn erase(&self, name: &str) -> Result;

    async fn clean(&self) -> Result;
}
