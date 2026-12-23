use crate::errors::{AdapterError, Result};
use crate::protocol::PromptBlock;

pub fn write_message(prompt: Vec<PromptBlock>) -> Result<String> {
    let parts = prompt.into_iter().map(write_block).collect::<Result<Vec<_>>>()?;
    let message = parts.join("\n\n");

    if message.trim().is_empty() {
        return Err(AdapterError::EmptyMessage);
    }

    Ok(message)
}

fn write_block(block: PromptBlock) -> Result<String> {
    match block {
        PromptBlock::Text { text } => Ok(text),
        PromptBlock::ResourceLink { name, uri } => Ok(format!("{name} ({uri})")),
        PromptBlock::Resource { resource } => {
            let text = resource.text.ok_or(AdapterError::Unsupported)?;
            Ok(format!("<file uri=\"{}\">\n{text}\n</file>", resource.uri))
        }
        PromptBlock::Unsupported => Err(AdapterError::Unsupported),
    }
}
