use reqwest::StatusCode;
use tanuki_plugin::protocol::{WebAnswer, WebRequest};

use crate::accounts::Accounts;
use crate::errors::{Result, TelegramError};
use crate::web::{empty, json};

pub async fn serve(accounts: &Accounts, request: WebRequest) -> Result<WebAnswer> {
    let user_id = request.user.ok_or(TelegramError::Unauthenticated)?.id;

    match (request.method.as_str(), request.route.as_deref().unwrap_or_default()) {
        ("GET", "/") => json(StatusCode::OK, &accounts.read(user_id).await?),
        ("POST", "/bots/{name}/links") => {
            let bot = request.bot.ok_or(TelegramError::Unauthenticated)?;
            json(StatusCode::CREATED, &accounts.create_link(user_id, bot.id).await?)
        }
        ("DELETE", "/accounts/{telegram_id}") => {
            let telegram_id = request.parameters.get("telegram_id").map(String::as_str).unwrap_or_default();
            accounts.unlink(user_id, read_number(telegram_id)?).await?;
            Ok(empty(StatusCode::NO_CONTENT))
        }
        _ => Err(TelegramError::RouteMissing),
    }
}

fn read_number(value: &str) -> Result<i64> {
    let malformed = |_| TelegramError::Malformed(format!("Invalid URL: Cannot parse `{value}` to a `i64`"));
    value.parse().map_err(malformed)
}
