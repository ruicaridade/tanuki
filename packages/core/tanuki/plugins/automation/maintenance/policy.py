from collections.abc import Mapping
from dataclasses import dataclass
from datetime import timedelta
from decimal import Decimal

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.clock import utc_now
from tanuki.lib.turns.model_catalog import ModelCatalog
from tanuki.models.bot import Bot
from tanuki.plugins.automation.maintenance.events import Incident, RecoveryEvent


@dataclass(frozen=True, kw_only=True)
class MaintenancePolicy:
    verifier_models: Mapping[str, str]
    verifier_fallbacks: Mapping[str, str]
    audit_rate: float
    audit_daily_limit: int
    audit_daily_budget: Decimal
    repair_attempts: int
    repair_budget: Decimal
    repair_cooldown: timedelta

    def __post_init__(self) -> None:
        if self.repair_attempts < 0 or self.repair_budget < 0 or self.repair_cooldown < timedelta():
            raise PluginRegistrationError("Repair limits must be nonnegative.")

        if not 0 <= self.audit_rate <= 1 or self.audit_daily_limit < 0 or self.audit_daily_budget < 0:
            raise PluginRegistrationError("Check the audit sampling rate and limits.")

        if any(primary == backup for primary, backup in self.verifier_fallbacks.items()):
            raise PluginRegistrationError("Choose a different fallback verifier.")

    def check_models(self, models: ModelCatalog) -> None:
        for mapping in (self.verifier_models, self.verifier_fallbacks):
            for model_id in {*mapping, *mapping.values()}:
                if not models.exists(model_id=model_id):
                    raise PluginRegistrationError(f"Unknown model in verifier configuration: {model_id}")

    @property
    def audits(self) -> bool:
        return bool(self.audit_rate and self.audit_daily_limit and self.audit_daily_budget)

    def verifier(self, bot: Bot) -> str:
        return self.verifier_models.get(bot.model_id, bot.model_id)

    def spent(self, incident: Incident) -> bool:
        return incident.cost >= self.repair_budget

    def exhausted(self, incident: Incident) -> bool:
        return incident.attempt >= self.repair_attempts or self.spent(incident=incident)

    def cooling(self, event: RecoveryEvent) -> bool:
        return utc_now() - event.occurred_at < self.repair_cooldown
