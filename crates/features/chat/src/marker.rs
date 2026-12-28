pub const INSTRUCTIONS: &str = "## Asking for input\n\
    When you cannot proceed without the user's answer or decision, send a clear \
    question as your last message and put [NEEDS_INPUT] on a line by itself at the very end of it. \
    Omit the marker for completed work and optional follow-up questions.";
const MARKER: &str = "[NEEDS_INPUT]";

pub fn needs_input(reply: &str) -> bool {
    let asked = |(question, last): (&str, &str)| last.trim() == MARKER && !question.trim().is_empty();
    reply.trim_end().rsplit_once('\n').is_some_and(asked)
}

pub fn without_marker(reply: &str) -> String {
    let kept: Vec<_> = reply.lines().filter(|line| line.trim() != MARKER).collect();
    kept.join("\n").trim_end().to_owned()
}
