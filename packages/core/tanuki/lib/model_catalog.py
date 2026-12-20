from collections.abc import Sequence
from dataclasses import dataclass, replace

from tanuki.errors.bot import BotModelError
from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.models import ModelChoice
from tanuki.lib.plugin import RuntimePlugin
from tanuki.schema.bot import BotModelAlternative


@dataclass(frozen=True)
class CatalogEntry:
    model_id: str
    runtime: RuntimePlugin
    choice: ModelChoice


class ModelCatalog:
    def __init__(
        self,
        runtimes: Sequence[RuntimePlugin],
        default_model_id: str | None,
    ) -> None:
        self.entries: dict[str, CatalogEntry] = {}
        self.names: dict[str, str] = {}

        choices = [(plugin, choice) for plugin in runtimes for choice in plugin.models()]
        labels: dict[str, list[str]] = {}
        for plugin, choice in choices:
            labels.setdefault(choice.name, []).append(f"{plugin.name} / {choice.name}")

        for plugin, choice in choices:
            alternatives = tuple(
                _qualify(alternative=alternative, runtime=plugin.name, labels=labels)
                for alternative in choice.alternatives
            )
            self._add(
                entry=CatalogEntry(
                    model_id=f"{plugin.name}:{choice.model_id}",
                    runtime=plugin,
                    choice=replace(choice, name=f"{plugin.name} / {choice.name}", alternatives=alternatives),
                )
            )

        self.default_model_id = default_model_id or next(iter(self.entries), "unassigned")

        if (self.entries or default_model_id is not None) and self.default_model_id not in self.entries:
            raise PluginRegistrationError(
                f"the default model {self.default_model_id!r} isn't provided by any plugin"
            )

    def listed(self) -> list[CatalogEntry]:
        return [
            entry
            for entry in self.entries.values()
            if not entry.choice.deprecated or entry.model_id == self.default_model_id
        ]

    def exists(self, model_id: str) -> bool:
        return model_id in self.entries

    def name(self, model_id: str) -> str:
        entry = self.entries.get(model_id)
        return model_id if entry is None else entry.choice.name

    def named(self, name: str) -> str:
        model_id = self.names.get(name)

        if model_id is None:
            raise BotModelError(model_id=name)

        return model_id

    def get(self, model_id: str) -> CatalogEntry:
        entry = self.entries.get(model_id)
        if entry is None:
            raise BotModelError(model_id=model_id)
        return entry

    def _add(self, entry: CatalogEntry) -> None:
        if entry.model_id in self.entries:
            raise PluginRegistrationError(f"model {entry.model_id!r} is provided twice")

        if entry.choice.name in self.names:
            raise PluginRegistrationError(f"two models are named {entry.choice.name!r}")

        self.entries[entry.model_id] = entry
        self.names[entry.choice.name] = entry.model_id


def _qualify(
    *, alternative: BotModelAlternative, runtime: str, labels: dict[str, list[str]]
) -> BotModelAlternative:
    candidates = labels.get(alternative.name, [])
    name = f"{runtime} / {alternative.name}"
    if name not in candidates:
        if len(candidates) != 1:
            raise PluginRegistrationError(
                f"runtime {runtime!r} suggests an unknown or ambiguous model {alternative.name!r}"
            )
        name = candidates[0]
    return BotModelAlternative(name=name, difference=alternative.difference)
