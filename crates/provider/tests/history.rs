use serde_json::{Value, json};
use tanuki_provider::{
    AssistantContent, Checkpoint, Image, ImageType, Message, Session, ToolContent, UserContent,
};

const PIXEL: &str = "iVBORw0KGgo=";

fn session(saved: &Value) -> Session {
    serde_json::from_value(saved.clone()).unwrap()
}

fn image(source: &str) -> Value {
    json!({"type": "image", "data": {"type": source, "value": PIXEL}, "media_type": "png"})
}

fn earlier_conversation() -> Value {
    json!({"summarized": true, "messages": [
        {"role": "user", "content": [{"type": "text", "text": "Will it rain?"}, image("base64")]},
        {
            "role": "assistant",
            "origin": {"api": "converse", "provider": "bedrock", "model": "example"},
            "stop": "tool_use",
            "content": [
                {"type": "reasoning", "text": "Look.", "native": {"item": {"signature": "c2ln"}}},
                {"type": "reasoning", "text": "", "redacted": true, "native": {"item": "cmVk"}},
                {"type": "text", "text": "Checking.", "citations": [{"url": "https://example.com/"}]},
                {"type": "opaque", "item": {"type": "web_search_call"}, "replay": "same_origin"},
                {
                    "type": "toolcall",
                    "id": {"provider": "call_1"},
                    "function": {"name": "forecast", "arguments": {"days": 2.0}},
                    "native": {"item": {"id": "fc_1"}, "fingerprint": 7},
                },
                {
                    "type": "toolcall",
                    "id": {"local": "made_up"},
                    "function": {"name": "photo", "arguments": {}, "invalid_arguments": "{\"a\": "},
                },
            ],
        },
        {"role": "user", "content": [
            {"type": "toolresult", "call": {"provider": "call_1"}, "name": "forecast", "content": [
                {"type": "json", "value": {"rain": 0.5}},
                image("base64"),
            ]},
            {
                "type": "toolresult",
                "call": {"local": "made_up"},
                "name": "photo",
                "content": [{"type": "text", "text": "No."}],
                "is_error": true,
            },
        ]},
    ]})
}

#[test]
fn an_earlier_conversation_keeps_everything_it_held() {
    let opened = session(&earlier_conversation());

    assert!(opened.summarized);
    let Message::Assistant(reply) = opened.messages[1].as_ref() else { panic!("not a reply") };
    assert_eq!(
        json!(reply.vendor),
        json!({"origin": {"api": "converse", "provider": "bedrock", "model": "example"}, "stop": "tool_use"})
    );
    assert_eq!(
        json!(reply.content),
        json!([
            {"type": "reasoning", "text": "Look.", "vendor": {"native": {"item": {"signature": "c2ln"}}}},
            {"type": "reasoning", "text": "", "redacted": true, "vendor": {"native": {"item": "cmVk"}}},
            {
                "type": "text",
                "text": "Checking.",
                "vendor": {"citations": [{"url": "https://example.com/"}]},
            },
            {
                "type": "opaque",
                "vendor": {"type": "opaque", "item": {"type": "web_search_call"}, "replay": "same_origin"},
            },
            {
                "type": "toolcall",
                "id": "call_1",
                "name": "forecast",
                "arguments": {"days": 2.0},
                "vendor": {"native": {"item": {"id": "fc_1"}, "fingerprint": 7}},
            },
            {
                "type": "toolcall",
                "id": "made_up",
                "name": "photo",
                "arguments": {},
                "invalid_arguments": "{\"a\": ",
                "vendor": {"local": true},
            },
        ])
    );

    let pixel = Image::base64(ImageType::Png, PIXEL);
    let Message::User { content } = opened.messages[2].as_ref() else { panic!("not an answer") };
    let [UserContent::ToolResult(forecast), UserContent::ToolResult(photo)] = content.as_slice() else {
        panic!("not two results")
    };
    assert_eq!(forecast.content[1], ToolContent::Image(pixel));
    assert_eq!((photo.call.as_str(), photo.is_error), ("made_up", true));
}

#[test]
fn a_converted_conversation_is_saved_with_its_version_and_reads_the_same() {
    let opened = session(&earlier_conversation());
    let checkpoint = json!({
        "session": earlier_conversation(),
        "earlier": 1,
        "usage": {
            "requests": 1, "input_tokens": 1, "output_tokens": 1, "cache_read_tokens": 0,
            "cache_write_tokens": 0, "tool_calls": 0, "cost_usd": null,
        },
        "run": {"format": 3},
    });

    let saved = json!(opened);
    let read: Checkpoint = serde_json::from_value(checkpoint).unwrap();

    assert_eq!(saved["version"], 1);
    assert_eq!(session(&saved), opened);
    assert_eq!(read.session, opened);
    assert_eq!(serde_json::from_value::<Checkpoint>(json!(read)).unwrap(), read);
}

#[test]
fn content_that_cannot_be_kept_becomes_a_placeholder() {
    let saved = json!({"messages": [{"role": "user", "content": [
        {"type": "image", "data": {"type": "url", "value": "https://example.com/a.png"}},
        {"type": "document", "data": {"type": "string", "value": "Notes"}, "media_type": "txt"},
        {"type": "audio", "data": {"type": "base64", "value": "AA=="}, "media_type": "mp3"},
    ]}]});

    let opened = session(&saved);

    let attachment = UserContent::text("[attachment]");
    let expected = Message::User { content: vec![attachment.clone(), attachment.clone(), attachment] };
    assert_eq!(*opened.messages[0], expected);
}

#[test]
fn a_format_this_release_does_not_know_is_an_error() {
    let newer = json!({"version": 2, "messages": [], "summarized": false});
    let unknown_role = json!({"messages": [{"role": "narrator", "content": []}]});
    let unknown_block = json!({"messages": [{"role": "assistant", "content": [{"type": "hologram"}]}]});

    for saved in [newer, unknown_role, unknown_block] {
        assert!(serde_json::from_value::<Session>(saved).is_err());
    }
}

#[test]
fn text_and_signed_reasoning_count_as_blank_only_without_vendor_data() {
    let signed =
        AssistantContent::Reasoning { text: String::new(), redacted: false, vendor: Some(json!({"a": 1})) };

    assert!(AssistantContent::text(" ").is_blank());
    assert!(!signed.is_blank());
    assert!(!signed.is_answer());
}
