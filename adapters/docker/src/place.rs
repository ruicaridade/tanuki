use std::fmt;
use std::net::Ipv4Addr;
use std::ops::RangeInclusive;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use tanuki_adapter::protocol::MachineNetwork;
use thiserror::Error;

const ONLINE: u8 = 18;
const OFFLINE: u8 = 19;
pub const PREFIX_LENGTH: u8 = 29;
pub const NUMBERS: RangeInclusive<u8> = 1..=250;

#[derive(Debug, Error)]
#[error("a place is online-<number> or offline-<number>")]
pub struct InvalidPlace;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Place {
    pub network: MachineNetwork,
    pub number: u8,
}

impl Place {
    pub fn subnet(self) -> String {
        format!("{}/{PREFIX_LENGTH}", self.address(0))
    }

    pub const fn way_out(self) -> Ipv4Addr {
        self.address(1)
    }

    pub const fn gateway(self) -> Ipv4Addr {
        self.address(2)
    }

    pub fn gateway_hardware(self) -> String {
        let [first, second, third, last] = self.gateway().octets();
        format!("02:00:{first:02x}:{second:02x}:{third:02x}:{last:02x}")
    }

    pub const fn computer(self) -> Ipv4Addr {
        self.address(3)
    }

    pub fn with_gateway(address: Ipv4Addr) -> Option<Self> {
        let [_, second, number, _] = address.octets();
        let network = match second {
            ONLINE => MachineNetwork::Public,
            OFFLINE => MachineNetwork::Offline,
            _ => return None,
        };

        Some(Self { network, number }).filter(|place| place.gateway() == address)
    }

    const fn address(self, last: u8) -> Ipv4Addr {
        let second = match self.network {
            MachineNetwork::Public => ONLINE,
            MachineNetwork::Offline => OFFLINE,
        };
        Ipv4Addr::new(198, second, self.number, last)
    }
}

impl fmt::Display for Place {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let network = match self.network {
            MachineNetwork::Public => "online",
            MachineNetwork::Offline => "offline",
        };
        write!(formatter, "{network}-{}", self.number)
    }
}

impl FromStr for Place {
    type Err = InvalidPlace;

    fn from_str(text: &str) -> Result<Self, InvalidPlace> {
        let (network, number) = text.split_once('-').ok_or(InvalidPlace)?;
        let network = match network {
            "online" => MachineNetwork::Public,
            "offline" => MachineNetwork::Offline,
            _ => return Err(InvalidPlace),
        };
        let number = number.parse().ok().filter(|number| NUMBERS.contains(number)).ok_or(InvalidPlace)?;

        Ok(Self { network, number })
    }
}

impl TryFrom<String> for Place {
    type Error = InvalidPlace;

    fn try_from(text: String) -> Result<Self, InvalidPlace> {
        text.parse()
    }
}

impl From<Place> for String {
    fn from(place: Place) -> Self {
        place.to_string()
    }
}
