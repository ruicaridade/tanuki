use std::collections::{HashMap, HashSet};

use chrono::TimeDelta;
use rust_decimal::Decimal;
use tanuki::clock::utc_now;
use tanuki::prelude::*;

use crate::events::{Incident, RecoveryEvent};

#[derive(Clone, Debug)]
pub struct MaintenancePolicy {
    pub verifier_models: HashMap<String, String>,
    pub verifier_fallbacks: HashMap<String, String>,
    pub audit_rate: f64,
    pub audit_daily_limit: usize,
    pub audit_daily_budget: Decimal,
    pub repair_attempts: u32,
    pub repair_budget: Decimal,
    pub repair_cooldown: TimeDelta,
}

impl Default for MaintenancePolicy {
    fn default() -> Self {
        Self {
            verifier_models: HashMap::new(),
            verifier_fallbacks: HashMap::new(),
            audit_rate: 0.05,
            audit_daily_limit: 10,
            audit_daily_budget: Decimal::new(25, 2),
            repair_attempts: 3,
            repair_budget: Decimal::ONE,
            repair_cooldown: TimeDelta::hours(1),
        }
    }
}

impl MaintenancePolicy {
    pub fn check(&self) -> Result {
        if self.repair_budget < Decimal::ZERO || self.repair_cooldown < TimeDelta::zero() {
            return Err(PluginError::registration("Repair limits must be nonnegative.").into());
        }

        if !(0.0..=1.0).contains(&self.audit_rate) || self.audit_daily_budget < Decimal::ZERO {
            return Err(PluginError::registration("Check the audit sampling rate and limits.").into());
        }

        if self.verifier_fallbacks.iter().any(|(primary, backup)| primary == backup) {
            return Err(PluginError::registration("Choose a different fallback verifier.").into());
        }

        Ok(())
    }

    pub fn check_models(&self, models: &ModelCatalog) -> Result {
        let chosen = self.verifier_models.iter().chain(&self.verifier_fallbacks);
        let chosen: HashSet<_> = chosen.flat_map(|(model_id, verifier)| [model_id, verifier]).collect();

        match chosen.into_iter().find(|model_id| models.find(model_id).is_none()) {
            Some(unknown) => {
                let reason = format!("Unknown model in verifier configuration: {unknown}");
                Err(PluginError::registration(reason).into())
            }
            None => Ok(()),
        }
    }

    pub fn audits(&self) -> bool {
        self.audit_rate > 0.0 && self.audit_daily_limit > 0 && self.audit_daily_budget > Decimal::ZERO
    }

    pub fn verifier(&self, bot: &Bot) -> String {
        self.verifier_models.get(&bot.model_id).unwrap_or(&bot.model_id).clone()
    }

    pub fn is_spent(&self, incident: &Incident) -> bool {
        incident.cost >= self.repair_budget
    }

    pub fn is_exhausted(&self, incident: &Incident) -> bool {
        incident.attempt >= self.repair_attempts || self.is_spent(incident)
    }

    pub fn is_cooling(&self, review: &On<dyn RecoveryEvent>) -> bool {
        utc_now() - review.occurred_at() < self.repair_cooldown
    }
}
