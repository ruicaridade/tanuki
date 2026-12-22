from collections.abc import Sequence
from importlib.metadata import distribution

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.plugin.base import Plugin


def load_plugins(*, names: Sequence[str]) -> list[Plugin]:
    if isinstance(names, str) or any(not name.strip() for name in names):
        raise PluginRegistrationError("expected a sequence of non-empty plugin names")
    if len(set(names)) != len(names):
        raise PluginRegistrationError("duplicate plugin names in configuration")
    if not names:
        return []

    available = distribution("tanuki").entry_points.select(group="tanuki.plugins")
    plugins: list[Plugin] = []
    for name in names:
        matches = available.select(name=name)
        if not matches:
            raise PluginRegistrationError(f"no bundled plugin named {name!r}")
        if len(matches) > 1:
            raise PluginRegistrationError(f"multiple installed tanuki.plugins entry points for {name!r}")

        try:
            (entry,) = matches
            factory = entry.load()
            plugin = factory()
        except Exception as error:
            raise PluginRegistrationError(
                f"could not load plugin {name!r}, check its dependencies and zero-argument factory"
            ) from error

        if not isinstance(plugin, Plugin) or plugin.name != name:
            raise PluginRegistrationError(f"entry point {name!r} must return a Plugin with the same name")
        plugins.append(plugin)

    return plugins
