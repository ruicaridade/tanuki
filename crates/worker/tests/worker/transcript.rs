use tanuki_protocol::HarnessMessage;
use tanuki_provider::Session;
use tanuki_worker::harness::transcript;

use crate::fakes::fixture;

fn lines(message: &HarnessMessage) -> Vec<(String, Option<String>)> {
    message.parts.iter().map(|part| (part.text.clone(), part.tool.clone())).collect()
}

#[test]
fn a_saved_conversation_reads_as_it_happened() {
    let session: Session = serde_json::from_value(fixture("conversation.json")).unwrap();
    let expected: Vec<HarnessMessage> = serde_json::from_value(fixture("transcript.json")).unwrap();

    let read = transcript(&session.messages).unwrap();

    assert_eq!(read.len(), expected.len());
    let prompt: Vec<String> = lines(&read[0]).into_iter().map(|(text, _)| text).collect();
    assert_eq!(prompt.join("\n"), expected[0].parts[0].text);
    for (read, expected) in read.iter().zip(&expected).skip(1) {
        assert_eq!((read.role, lines(read)), (expected.role, lines(expected)));
    }
}
