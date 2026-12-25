use futures::stream::{self, StreamExt};

use crate::client::ComposioApi;
use crate::schema::{AppListItem, AppRules};

const AT_ONCE: usize = 5;

pub async fn list_apps(api: &ComposioApi, rules: Vec<AppRules>) -> Vec<AppListItem> {
    let found = stream::iter(rules).map(|rules| async move {
        let (accounts, problem) = match api.accounts(&rules.app).await {
            Ok(accounts) => (accounts, None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        AppListItem { rules, accounts: accounts.into_iter().map(Into::into).collect(), problem }
    });
    found.buffered(AT_ONCE).collect().await
}
