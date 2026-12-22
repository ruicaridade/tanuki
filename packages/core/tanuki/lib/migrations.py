import argparse
from collections.abc import Mapping, Sequence
from importlib import import_module
from pathlib import Path

from alembic import command
from alembic.config import Config
from alembic.script import ScriptDirectory

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.settings import TanukiSettings
from tanuki.plugin.base import Plugin

ALEMBIC_CONFIG = Path(__file__).resolve().parents[1] / "alembic.ini"
VERSION_TABLE = "alembic_version"


def migrate() -> None:
    upgrade(database_url=TanukiSettings().database_url, plugins=())


def upgrade(database_url: str, plugins: Sequence[Plugin]) -> None:
    for config in (_core_config(), *_plugin_configs(plugins=plugins).values()):
        config.attributes["database_url"] = database_url
        command.upgrade(config=config, revision="head")


def read_migration_heads(plugins: Sequence[Plugin]) -> Mapping[str, frozenset[str]]:
    configs = {VERSION_TABLE: _core_config(), **_plugin_configs(plugins=plugins)}
    return {
        table: frozenset(ScriptDirectory.from_config(config).get_heads()) for table, config in configs.items()
    }


def create_migration() -> None:
    parser = argparse.ArgumentParser(description="Create a migration for a plugin's own tables")
    parser.add_argument("plugin", help="the plugin class, as in forecast.plugin:ForecastPlugin")
    parser.add_argument("message", help="what the migration changes")
    arguments = parser.parse_args()

    module, _, name = arguments.plugin.partition(":")
    plugin = getattr(import_module(module), name)()
    configs = _plugin_configs(plugins=[plugin])

    if not configs:
        raise PluginRegistrationError(f"plugin {plugin.name!r} declares no tables")

    for config in configs.values():
        command.revision(config=config, message=arguments.message, autogenerate=True)


def _core_config() -> Config:
    return Config(file_=ALEMBIC_CONFIG)


def _plugin_configs(plugins: Sequence[Plugin]) -> dict[str, Config]:
    configs: dict[str, Config] = {}

    for plugin in plugins:
        if plugin.tables is None:
            continue

        version_table = f"{VERSION_TABLE}_{plugin.name}"
        config = Config(file_=ALEMBIC_CONFIG)
        config.set_main_option(name="version_locations", value=str(plugin.tables.migrations))
        config.attributes["metadata"] = plugin.tables.metadata
        config.attributes["table_prefix"] = plugin.name
        config.attributes["version_table"] = version_table
        configs[version_table] = config

    return configs
