use sha2::{Digest, Sha256};

const PRIVATE_PREFIX: &str = "private";
const ACTOR_LIMIT: usize = 100;

pub fn split_message(text: &str, limit: usize) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = text.trim();

    while !rest.is_empty() {
        let mut units = 0;
        let overflow = rest.char_indices().find(|(_, character)| {
            units += character.len_utf16();
            units > limit
        });
        let cut = overflow.map_or(rest.len(), |(end, _)| {
            let head = &rest[..end];
            head.rfind('\n').or_else(|| head.rfind(' ')).filter(|cut| *cut > 0).unwrap_or(end)
        });

        parts.push(rest[..cut].trim_end());
        rest = rest[cut..].trim_start();
    }

    parts
}

pub fn private_memory_actor(parts: &[&str]) -> String {
    let actor = format!("{PRIVATE_PREFIX}-{}", parts.join("-"));

    if actor.chars().count() <= ACTOR_LIMIT {
        return actor;
    }

    format!("{PRIVATE_PREFIX}-{}", hex::encode(Sha256::digest(actor)))
}
