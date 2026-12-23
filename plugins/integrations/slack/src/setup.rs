use tanuki::prelude::*;
use tanuki::secrets::SecretSeal;

use crate::errors::SlackError;

pub const EVENTS_PATH: &str = "/events/slack";
pub const CALLBACK_PATH: &str = "/plugins/slack/oauth/callback";

#[derive(Service)]
pub struct Setup {
    context: Dep<Context>,
    seal: Dep<SecretSeal>,
}

impl Setup {
    pub fn url(&self, path: &str) -> Result<String> {
        let public = self.context.settings.public_url.as_ref().ok_or(SlackError::NotConfigured)?;
        Ok(format!("{}{path}", public.as_str().trim_end_matches('/')))
    }

    pub fn configured(&self) -> bool {
        self.context.settings.public_url.is_some() && self.seal.available()
    }

    pub fn require(&self) -> Result {
        if self.configured() { Ok(()) } else { Err(SlackError::NotConfigured.into()) }
    }
}
