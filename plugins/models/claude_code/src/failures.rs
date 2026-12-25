use tanuki_provider::ModelError;

const SIGNED_OUT: [&str; 3] = ["invalid api key", "not logged in", "/login"];
const SPENT: [&str; 7] = [
    "you've hit your",
    "you've reached your",
    "you are out of",
    "you're out of",
    "usage limit reached",
    "credit balance is too low",
    "insufficient credits",
];

pub const SIGN_IN: &str =
    "I'm not signed in to Claude Code. My owner can sign me in on my page in the dashboard.";

pub fn failure(reason: &str) -> ModelError {
    let said = reason.to_lowercase();
    let says = |phrases: &[&str]| phrases.iter().any(|phrase| said.contains(phrase));
    let status = said.split_once("api error: ").and_then(|(_, rest)| rest.get(..3)?.parse::<u16>().ok());

    if status == Some(401) || says(&SIGNED_OUT) {
        return ModelError::Refused(SIGN_IN.to_owned());
    }
    if says(&SPENT) || matches!(status, Some(400 | 403 | 404 | 413 | 422)) {
        return ModelError::Refused(format!("Claude Code couldn't answer: {reason}"));
    }

    ModelError::Answer(format!("Claude Code reported: {reason}"))
}
