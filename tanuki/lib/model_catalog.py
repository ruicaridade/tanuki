from collections.abc import Mapping, Sequence
from dataclasses import dataclass

from tanuki.errors.bot import BotModelError
from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.models import ModelChoice
from tanuki.lib.plugin import HarnessPlugin, ModelPlugin


@dataclass(frozen=True)
class CatalogEntry:
    model_id: str
    provider: ModelPlugin | None
    harness: HarnessPlugin
    choice: ModelChoice


class ModelCatalog:
    def __init__(
        self,
        plugins: Sequence[ModelPlugin | HarnessPlugin],
        harnesses: Mapping[str, HarnessPlugin],
        default_model_id: str | None,
    ) -> None:
        self.entries: dict[str, CatalogEntry] = {}
        self.names: dict[str, str] = {}

        for plugin in plugins:
            harness = plugin if isinstance(plugin, HarnessPlugin) else harnesses.get(plugin.harness.name)
            if harness is None or (
                isinstance(plugin, ModelPlugin) and not isinstance(harness, plugin.harness)
            ):
                raise PluginRegistrationError(f"missing or incompatible harness for {plugin.name!r}")

            for choice in plugin.models():
                self._add(
                    entry=CatalogEntry(
                        model_id=f"{plugin.name}:{choice.model_id}",
                        provider=plugin if isinstance(plugin, ModelPlugin) else None,
                        harness=harness,
                        choice=choice,
                    )
                )

        if not self.entries:
            raise PluginRegistrationError("no plugin provides a model; register a model plugin")

        for entry in self.entries.values():
            for alternative in entry.choice.alternatives:
                if alternative.name not in self.names:
                    raise PluginRegistrationError(
                        f"model {entry.model_id!r} suggests {alternative.name!r}, which no plugin provides"
                    )

        self.default_model_id = default_model_id or next(iter(self.entries))

        if self.default_model_id not in self.entries:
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
