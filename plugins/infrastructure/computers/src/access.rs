use rand::RngExt;
use rand::distr::Alphanumeric;
use rcgen::generate_simple_self_signed;
use tanuki::Result;

use crate::errors::ComputerError;

pub const SERVER_NAME: &str = "computer";
const TOKEN_LENGTH: usize = 48;

#[derive(Clone)]
pub struct Access {
    pub token: String,
    pub certificate: String,
    pub key: String,
}

impl Access {
    pub fn new() -> Result<Self> {
        let own = generate_simple_self_signed([SERVER_NAME.to_owned()]).map_err(ComputerError::from)?;
        let token = rand::rng().sample_iter(Alphanumeric).take(TOKEN_LENGTH).map(char::from).collect();

        Ok(Self { token, certificate: own.cert.pem(), key: own.signing_key.serialize_pem() })
    }
}
