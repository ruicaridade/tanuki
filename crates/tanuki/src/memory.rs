use sha2::{Digest, Sha256};

pub const PUBLIC_MEMORY_ACTOR: &str = "public";
const PRIVATE_PREFIX: &str = "private";
const LIMIT: usize = 100;

pub fn private_memory_actor(parts: &[&str]) -> String {
    let actor = format!("{PRIVATE_PREFIX}-{}", parts.join("-"));

    if actor.chars().count() <= LIMIT {
        return actor;
    }

    format!("{PRIVATE_PREFIX}-{}", hex::encode(Sha256::digest(actor)))
}
