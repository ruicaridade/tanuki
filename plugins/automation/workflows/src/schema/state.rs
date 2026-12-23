use tanuki::prelude::*;
use tanuki::text;

text!(pub StateName(1..=100) matching r"^[a-zA-Z0-9_.:-]{1,100}$");
text!(pub StateValue(0..=16000));

#[schema]
pub struct StateKey {
    pub name: StateName,
}

#[schema]
pub struct StateUpdate {
    pub name: StateName,
    pub value: StateValue,
    #[garde(range(min = 0))]
    #[schemars(range(min = 0))]
    #[schema(minimum = 0)]
    pub revision: i32,
}

#[schema]
pub struct StateDetail {
    pub name: StateName,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub revision: i32,
    #[serde(default)]
    pub conflict: bool,
}
