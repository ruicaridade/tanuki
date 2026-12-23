use std::collections::HashMap;

use genai_prices::{Calculator, PriceRequest, Usage, calculate};
use rust_decimal::Decimal;
use tanuki_protocol::TurnUsage;

use super::ChatModel;

const PROVIDER: &str = "aws";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input: Decimal,
    pub cache_read: Decimal,
    pub cache_write: Decimal,
    pub output: Decimal,
}

impl Price {
    fn cost(&self, usage: &TurnUsage) -> Decimal {
        let fresh = usage.input_tokens.saturating_sub(usage.cache_read_tokens + usage.cache_write_tokens);
        let total = Decimal::from(fresh) * self.input
            + Decimal::from(usage.cache_read_tokens) * self.cache_read
            + Decimal::from(usage.cache_write_tokens) * self.cache_write
            + Decimal::from(usage.output_tokens) * self.output;

        total / Decimal::from(1_000_000)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Pricing {
    per_million: HashMap<String, Price>,
}

impl Pricing {
    pub fn new(per_million: impl IntoIterator<Item = (String, Price)>) -> Self {
        Self { per_million: per_million.into_iter().collect() }
    }

    pub fn cost(&self, model: &ChatModel, usage: &TurnUsage) -> Option<Decimal> {
        if let Some(price) = self.per_million.get(&model.id) {
            return Some(price.cost(usage));
        }

        catalogued(&model.id, usage).or_else(|| catalogued(model.priced_like.as_deref()?, usage))
    }
}

pub fn context_window(model: &str) -> Option<u32> {
    let provider = Calculator::bundled().providers().find(|provider| provider.id() == PROVIDER)?;
    let listed = provider.models().find(|listed| listed.id() == model)?;

    listed.context_window()?.try_into().ok()
}

fn catalogued(model: &str, usage: &TurnUsage) -> Option<Decimal> {
    let counts = Usage::from([
        ("input_tokens", usage.input_tokens as f64),
        ("cache_read_tokens", usage.cache_read_tokens as f64),
        ("cache_write_tokens", usage.cache_write_tokens as f64),
        ("output_tokens", usage.output_tokens as f64),
    ]);
    let request = PriceRequest::new(model, &counts).with_provider_id(PROVIDER);

    Decimal::try_from(calculate(&request).ok()?.total_price).ok()
}
