use std::sync::LazyLock;

use opentelemetry::metrics::Counter;
use opentelemetry::{KeyValue, global};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde_json::Value;
use strum::IntoStaticStr;
use tanuki::hooks::HookWaiting;
use tanuki::protocol::{HarnessResult, TurnUsage};
use tanuki::tracing::field::Empty;
use tanuki::tracing::{Instrument, Span, info_span};
use tanuki::turn::HarnessTurn;
use tanuki::{Error, Result};

use crate::services::TurnError;
use crate::telemetry::{API, METER};

struct Instruments {
    tokens: Counter<u64>,
    cost: Counter<f64>,
    requests: Counter<u64>,
    attempts: Counter<u64>,
}

static INSTRUMENTS: LazyLock<Instruments> = LazyLock::new(|| {
    let meter = global::meter(METER);
    Instruments {
        tokens: meter
            .u64_counter("tanuki.bot.tokens")
            .with_unit("{token}")
            .with_description("Tokens bots used, by token type")
            .build(),
        cost: meter
            .f64_counter("tanuki.bot.cost")
            .with_unit("USD")
            .with_description("Estimated cost of bot model requests")
            .build(),
        requests: meter
            .u64_counter("tanuki.bot.requests")
            .with_unit("{request}")
            .with_description("Model requests bots made")
            .build(),
        attempts: meter
            .u64_counter("tanuki.harness.attempts")
            .with_unit("{attempt}")
            .with_description("Harness runs observed by Tanuki, including retries")
            .build(),
    }
});

#[derive(Clone, Copy, PartialEq, IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
enum Outcome {
    Completed,
    Failed,
    WaitingForApproval,
    Cancelled,
}

struct Attempt<'a> {
    turn: &'a HarnessTurn,
    span: Span,
    total: Option<TurnUsage>,
    outcome: Outcome,
}

pub async fn dispatch(turn: &HarnessTurn) -> Result<HarnessResult> {
    let mut attempt = Attempt::start(turn);
    let result = attempt.run().await;

    attempt.outcome = match &result {
        Ok(_) => Outcome::Completed,
        Err(error) if error.is::<HookWaiting>() => Outcome::WaitingForApproval,
        Err(_) => Outcome::Failed,
    };

    result
}

impl<'a> Attempt<'a> {
    fn start(turn: &'a HarnessTurn) -> Self {
        let runtime = turn.model.runtime();
        let harness: Option<&'static str> = runtime.worker_harness().map(Into::into);
        let span = info_span!(
            "tanuki.harness.run",
            tanuki.bot.id = %turn.context.bot.id,
            tanuki.bot.name = turn.context.bot.name,
            tanuki.plugin = turn.context.origin_plugin.as_deref().unwrap_or(API),
            gen_ai.request.model = turn.model.model_id,
            tanuki.runtime = runtime.name(),
            tanuki.harness = harness,
            tanuki.outcome = Empty,
            otel.status_code = Empty,
        );

        Self { turn, span, total: None, outcome: Outcome::Cancelled }
    }

    async fn run(&mut self) -> Result<HarnessResult> {
        let runtime = self.turn.model.runtime();
        let result = runtime.dispatch(self.turn).instrument(self.span.clone()).await?;

        self.total = Some(result.usage);
        self.turn.journal.check_replay()?;
        self.check_output(&result)?;
        Ok(result)
    }

    fn check_output(&self, result: &HarnessResult) -> Result {
        let Some(output) = &self.turn.output else {
            return Ok(());
        };

        let checked =
            serde_json::from_str::<Value>(&result.output).map_err(Error::from).and_then(output.check);
        checked.map_err(|_| TurnError::StructuredOutput { usage: result.usage }.into())
    }

    fn labels(&self) -> Vec<KeyValue> {
        let runtime = self.turn.model.runtime();
        let context = &self.turn.context;
        let mut labels = vec![
            KeyValue::new("tanuki.bot.id", context.bot.id.to_string()),
            KeyValue::new("tanuki.bot.name", context.bot.name.clone()),
            KeyValue::new("tanuki.plugin", context.origin_plugin.clone().unwrap_or_else(|| API.to_owned())),
            KeyValue::new("gen_ai.request.model", self.turn.model.model_id.clone()),
            KeyValue::new("tanuki.runtime", runtime.name().to_owned()),
        ];

        if let Some(harness) = runtime.worker_harness() {
            labels.push(KeyValue::new("tanuki.harness", harness.to_string()));
        }

        labels
    }
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        let outcome: &'static str = self.outcome.into();
        let labels = self.labels();

        self.span.record("tanuki.outcome", outcome);

        if self.outcome == Outcome::Failed {
            self.span.record("otel.status_code", "ERROR");
        }

        let outcome = [labels.as_slice(), &[KeyValue::new("tanuki.outcome", outcome)]].concat();
        INSTRUMENTS.attempts.add(1, &outcome);
        record(&live_usage(self.turn, self.total), &labels);
    }
}

fn live_usage(turn: &HarnessTurn, total: Option<TurnUsage>) -> TurnUsage {
    let ledger = turn.usage.entries();
    let fresh: TurnUsage = ledger.fresh.iter().copied().sum();

    let Some(total) = total else {
        return fresh;
    };

    let restored: TurnUsage = ledger.restored.iter().copied().sum();
    let reported = fresh.cost_usd.filter(|_| !ledger.fresh.is_empty());
    let cost_usd = match total.cost_usd.zip(restored.cost_usd) {
        Some((total, restored)) => Some((total - restored).max(reported.unwrap_or_default())),
        None => reported,
    };
    let newest =
        |field: fn(&TurnUsage) -> u64| field(&fresh).max(field(&total).saturating_sub(field(&restored)));

    TurnUsage {
        requests: newest(|usage| usage.requests),
        input_tokens: newest(|usage| usage.input_tokens),
        cache_read_tokens: newest(|usage| usage.cache_read_tokens),
        cache_write_tokens: newest(|usage| usage.cache_write_tokens),
        output_tokens: newest(|usage| usage.output_tokens),
        cost_usd,
        tool_calls: newest(|usage| usage.tool_calls),
    }
}

fn record(usage: &TurnUsage, labels: &[KeyValue]) {
    let tokens = [
        ("input", usage.input_tokens),
        ("cache_read", usage.cache_read_tokens),
        ("cache_write", usage.cache_write_tokens),
        ("output", usage.output_tokens),
    ];
    let cost = usage.cost_usd.filter(|cost| *cost > Decimal::ZERO);

    if usage.requests == 0 && tokens.iter().all(|(_, amount)| *amount == 0) && cost.is_none() {
        return;
    }

    INSTRUMENTS.requests.add(usage.requests, labels);

    for (kind, amount) in tokens {
        let labels = [labels, &[KeyValue::new("gen_ai.token.type", kind)]].concat();
        INSTRUMENTS.tokens.add(amount, &labels);
    }

    if let Some(cost) = cost.and_then(|cost| cost.to_f64()) {
        INSTRUMENTS.cost.add(cost, labels);
    }
}
