use genai_prices::{Calculator, PriceRequest, Usage, calculate};
use rust_decimal::Decimal;
use tanuki_protocol::TurnUsage;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input: Decimal,
    pub cache_read: Decimal,
    pub cache_write: Decimal,
    pub output: Decimal,
}

impl Price {
    pub(crate) fn cost(&self, usage: &TurnUsage) -> Decimal {
        let fresh = usage.input_tokens.saturating_sub(usage.cache_read_tokens + usage.cache_write_tokens);
        let total = Decimal::from(fresh) * self.input
            + Decimal::from(usage.cache_read_tokens) * self.cache_read
            + Decimal::from(usage.cache_write_tokens) * self.cache_write
            + Decimal::from(usage.output_tokens) * self.output;

        total / Decimal::from(1_000_000)
    }
}

pub(crate) fn listed_context_window(catalogue: &str, model: &str) -> Option<u32> {
    let provider = Calculator::bundled().providers().find(|provider| provider.id() == catalogue)?;
    let listed = provider.models().find(|listed| listed.id() == model)?;

    listed.context_window()?.try_into().ok()
}

pub(crate) fn listed_cost(catalogue: &str, model: &str, usage: &TurnUsage) -> Option<Decimal> {
    let counts = Usage::from([
        ("input_tokens", usage.input_tokens as f64),
        ("cache_read_tokens", usage.cache_read_tokens as f64),
        ("cache_write_tokens", usage.cache_write_tokens as f64),
        ("output_tokens", usage.output_tokens as f64),
    ]);
    let request = PriceRequest::new(model, &counts).with_provider_id(catalogue);

    Decimal::try_from(calculate(&request).ok()?.total_price).ok()
}
