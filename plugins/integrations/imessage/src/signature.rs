use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

const SECRET_PREFIX: &str = "whsec_";
const VERSION: &str = "v1,";
const TOLERANCE: u64 = 5 * 60;

pub struct Signature {
    id: String,
    timestamp: i64,
    signatures: String,
}

impl Signature {
    pub fn read(headers: &[(String, String)]) -> Option<Self> {
        let header = |wanted: &str| {
            let mut named = headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case(wanted));
            named.next().map(|(_, value)| value.as_str())
        };

        Some(Self {
            id: header("webhook-id")?.to_owned(),
            timestamp: header("webhook-timestamp")?.parse().ok()?,
            signatures: header("webhook-signature")?.to_owned(),
        })
    }

    pub fn covers(&self, secret: &str, body: &[u8]) -> bool {
        let fresh = self.timestamp.abs_diff(Utc::now().timestamp()) <= TOLERANCE;
        let key = BASE64_STANDARD.decode(secret.strip_prefix(SECRET_PREFIX).unwrap_or(secret));
        let Some(mut signed) = key.ok().and_then(|key| Hmac::<Sha256>::new_from_slice(&key).ok()) else {
            return false;
        };

        signed.update(format!("{}.{}.", self.id, self.timestamp).as_bytes());
        signed.update(body);

        fresh
            && self
                .signatures
                .split(' ')
                .filter_map(|signature| BASE64_STANDARD.decode(signature.strip_prefix(VERSION)?).ok())
                .any(|signature| signed.clone().verify_slice(&signature).is_ok())
    }
}
