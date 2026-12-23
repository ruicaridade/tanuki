use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum MessageError {
    #[error("this event doesn't come from Photon")]
    #[failure(status = UNAUTHORIZED, name = "PhotonSignatureError")]
    Unverified,
    #[error("the bot has no working iMessage connection")]
    #[failure(status = CONFLICT, permanent, unwritten, name = "PhotonDisconnectedError")]
    Disconnected,
    #[error("the turn didn't start from an iMessage")]
    #[failure(permanent, name = "PhotonEventError")]
    Event,
    #[error("there is no such iMessage account")]
    #[failure(status = NOT_FOUND, name = "PhotonAccountNotFoundError")]
    AccountMissing,
    #[error("another bot already uses this Photon project; create one project for each")]
    #[failure(permanent, name = "PhotonProjectTakenError")]
    ProjectTaken,
    #[error("Photon can only reach Tanuki when TANUKI_PUBLIC_URL is an https address")]
    #[failure(permanent, name = "PhotonAddressError")]
    Address,
}
