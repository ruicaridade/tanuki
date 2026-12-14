from pathlib import Path

from alembic import command
from alembic.config import Config
from alembic.script import ScriptDirectory

ALEMBIC_CONFIG = Path(__file__).resolve().parents[1] / "alembic.ini"


def migrate() -> None:
    command.upgrade(config=Config(file_=ALEMBIC_CONFIG), revision="head")


def read_migration_heads() -> frozenset[str]:
    config = Config(file_=ALEMBIC_CONFIG)
    return frozenset(ScriptDirectory.from_config(config).get_heads())
