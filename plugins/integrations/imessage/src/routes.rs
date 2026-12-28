use reqwest::StatusCode;
use tanuki_plugin::protocol::{WebAnswer, WebRequest};

use crate::accounts::Accounts;
use crate::errors::{MessageError, RequestError, Result};
use crate::schema::ImessageLinkCreate;
use crate::web;

pub async fn answer(accounts: &Accounts, request: &WebRequest) -> Result<WebAnswer> {
    let user = request.user.as_ref().ok_or(RequestError::Unauthenticated)?;

    match (request.method.as_str(), request.route.as_deref()) {
        ("GET", Some("/")) => web::json(StatusCode::OK, &accounts.read(user).await?),
        ("POST", Some("/bots/{name}/links")) => {
            let bot = request.bot.as_ref().ok_or(MessageError::Disconnected)?;
            let draft = ImessageLinkCreate::read(&web::body(request)?)?;
            web::json(StatusCode::CREATED, &accounts.create_link(user, bot.id, &draft.handle).await?)
        }
        ("DELETE", Some("/accounts/{handle}")) => {
            let handle = request.parameters.get("handle").ok_or(MessageError::AccountMissing)?;
            let unlinked = accounts.unlink(user, handle).await?;
            Ok(WebAnswer { events: vec![unlinked], ..web::empty(StatusCode::NO_CONTENT) })
        }
        _ => Err(RequestError::Unknown.into()),
    }
}
