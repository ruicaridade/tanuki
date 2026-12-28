use std::str::FromStr;

use serde::Deserialize;
use tanuki_adapter::protocol::{IsolationLevel, IsolationOffer};
use thiserror::Error;

#[derive(Debug, Error)]
#[error("expected gvisor, container or both, such as gvisor,container")]
pub struct InvalidIsolation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Isolation {
    Gvisor { runtime: String },
    Container,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Preference(Vec<Isolation>);

impl Isolation {
    pub fn offer(&self) -> IsolationOffer {
        let (level, name) = match self {
            Self::Gvisor { .. } => (IsolationLevel::Sandbox, "gVisor"),
            Self::Container => (IsolationLevel::Container, "Container"),
        };
        IsolationOffer { level, name: name.to_owned() }
    }

    pub fn runtime(&self) -> Option<&str> {
        match self {
            Self::Gvisor { runtime } => Some(runtime),
            Self::Container => None,
        }
    }
}

impl Preference {
    pub fn available(&self, runtimes: &[String]) -> Vec<Isolation> {
        let installed = |isolation: &&Isolation| match isolation.runtime() {
            Some(runtime) => runtimes.iter().any(|one| one == runtime),
            None => true,
        };
        self.0.iter().filter(installed).cloned().collect()
    }
}

impl Default for Preference {
    fn default() -> Self {
        Self(vec![Isolation::Gvisor { runtime: "runsc".to_owned() }, Isolation::Container])
    }
}

impl FromStr for Isolation {
    type Err = InvalidIsolation;

    fn from_str(text: &str) -> Result<Self, InvalidIsolation> {
        match text.split_once('=').unwrap_or((text, "")) {
            ("gvisor", "") => Ok(Self::Gvisor { runtime: "runsc".to_owned() }),
            ("gvisor", runtime) => Ok(Self::Gvisor { runtime: runtime.to_owned() }),
            ("container", "") => Ok(Self::Container),
            _ => Err(InvalidIsolation),
        }
    }
}

impl TryFrom<String> for Preference {
    type Error = InvalidIsolation;

    fn try_from(text: String) -> Result<Self, InvalidIsolation> {
        let wanted: Vec<Isolation> =
            text.split(',').map(|one| one.trim().parse()).collect::<Result<_, _>>()?;
        Ok(Self(wanted))
    }
}
