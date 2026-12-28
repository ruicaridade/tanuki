use rand::RngExt;
use rand::distr::Alphanumeric;
use rcgen::generate_simple_self_signed;
use tanuki::Result;
use tanuki::protocol::MachineAccess;

use crate::errors::ComputerError;

pub const SERVER_NAME: &str = "computer";
const TOKEN_LENGTH: usize = 48;

pub fn new_access() -> Result<MachineAccess> {
    let own = generate_simple_self_signed([SERVER_NAME.to_owned()]).map_err(ComputerError::from)?;
    let token = rand::rng().sample_iter(Alphanumeric).take(TOKEN_LENGTH).map(char::from).collect();

    Ok(MachineAccess { token, certificate: own.cert.pem(), key: own.signing_key.serialize_pem() })
}
