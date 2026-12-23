mod incoming;
mod outgoing;
mod thinking;

pub use incoming::{answer_content, response};
pub use outgoing::{conversation, message};

const PROVIDER: &str = "bedrock";
const CONTEXT: &str = "context";
