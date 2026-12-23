use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum TelegramError {
    #[error("this update doesn't come from Telegram")]
    #[failure(status = UNAUTHORIZED, name = "TelegramSignatureError")]
    Unverified,
    #[error("the bot has no working Telegram connection")]
    #[failure(status = CONFLICT, permanent, unwritten, name = "TelegramDisconnectedError")]
    Disconnected,
    #[error("the turn didn't start from a Telegram message")]
    #[failure(permanent, name = "TelegramEventError")]
    Event,
    #[error("there is no such Telegram account")]
    #[failure(status = NOT_FOUND, name = "TelegramAccountNotFoundError")]
    AccountMissing,
    #[error("another bot already uses this token; create one bot in @BotFather for each")]
    #[failure(permanent, name = "TelegramTokenTakenError")]
    TokenTaken,
    #[error("Telegram can only reach Tanuki when TANUKI_PUBLIC_URL is an https address")]
    #[failure(permanent, name = "TelegramAddressError")]
    Address,
}
