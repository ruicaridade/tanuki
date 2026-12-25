use tanuki::prelude::*;

use crate::catalog::AppSlug;

#[event("composio.sign_in_link.opened", starts_workflows = false)]
pub struct SignInLinkOpened {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub user_id: Uuid,
    pub app: AppSlug,
}
