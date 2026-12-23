pub const INSTRUCTIONS: &str = "When you cannot proceed without the user's answer or decision, ask a clear \
    question and append [NEEDS_INPUT] on a line by itself at the very end. \
    Omit the marker for completed work and optional follow-up questions.";
const MARKER: &str = "[NEEDS_INPUT]";

pub fn needs_input(reply: &str) -> bool {
    question(reply).is_some()
}

pub fn without_marker(reply: String) -> String {
    match question(&reply) {
        Some(question) => question.to_owned(),
        None => reply,
    }
}

fn question(reply: &str) -> Option<&str> {
    let (question, last) = reply.trim_end().rsplit_once('\n')?;
    let asked = last.trim() == MARKER && !question.trim().is_empty();
    asked.then(|| question.trim_end())
}
