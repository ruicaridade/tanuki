use thiserror::Error;

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("the model provider couldn't answer: {0}")]
    Unavailable(String),
    #[error("the model provider couldn't answer: {0}")]
    Rejected(String),
    #[error("the model provider couldn't answer: {0}")]
    Overflow(String),
    #[error("the model's answer can't be used: {0}")]
    Answer(String),
    #[error("the provider doesn't have the model {0:?}")]
    Unknown(String),
    #[error("{0}")]
    Refused(String),
    #[error("the model provider's program disconnected: {0}")]
    Disconnected(String),
}

impl ModelError {
    pub fn is_overflow(&self) -> bool {
        matches!(self, Self::Overflow(_))
    }

    pub fn is_permanent(&self) -> bool {
        match self {
            Self::Unavailable(_) | Self::Answer(_) | Self::Disconnected(_) => false,
            Self::Rejected(_) | Self::Overflow(_) | Self::Unknown(_) | Self::Refused(_) => true,
        }
    }
}
