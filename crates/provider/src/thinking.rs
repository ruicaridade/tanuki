use rig_core::catalog::ReasoningSupport;
use rig_core::completion::Effort;
use serde::Deserialize;
use serde::de::IntoDeserializer;
use serde::de::value::{Error, StrDeserializer};
use tanuki_protocol::{ModelChoice, ThinkingLevel};

const USUAL: [Effort; 3] = [Effort::Low, Effort::Medium, Effort::High];

pub fn with_efforts(choice: ModelChoice, support: &ReasoningSupport) -> ModelChoice {
    let (levels, default) = match support {
        ReasoningSupport::Unknown { default } => (USUAL.as_slice(), default),
        ReasoningSupport::Listed { levels, default, .. } => (levels.as_slice(), default),
        _ => return choice,
    };

    choice.with_thinking(levels.iter().map(Effort::as_str), default.as_ref().map(Effort::as_str))
}

pub fn effort(level: &ThinkingLevel) -> Option<Effort> {
    let name: StrDeserializer<'_, Error> = level.as_str().into_deserializer();
    Effort::deserialize(name).ok()
}
