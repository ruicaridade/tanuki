use tanuki_protocol::PluginFailure;

pub type Result<T = (), E = Refusal> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
#[error("{}", .0.message)]
pub struct Refusal(pub PluginFailure);

impl Refusal {
    pub fn new(message: impl ToString) -> Self {
        Self(PluginFailure { message: message.to_string(), ..PluginFailure::default() })
    }

    pub fn permanent(message: impl ToString) -> Self {
        Self(PluginFailure { permanent: true, ..Self::new(message).0 })
    }

    pub fn unwritten(message: impl ToString) -> Self {
        Self(PluginFailure { unwritten: true, ..Self::new(message).0 })
    }

    pub fn refused(message: impl ToString) -> Self {
        Self(PluginFailure { permanent: true, unwritten: true, ..Self::new(message).0 })
    }
}
