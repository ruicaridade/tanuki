from pathlib import Path

from alembic.config import Config
from alembic.script import ScriptDirectory

ALEMBIC_CONFIG = Path(__file__).resolve().parents[2] / "alembic.ini"


def read_migration_heads() -> frozenset[str]:
    config = Config(file_=ALEMBIC_CONFIG)
    return frozenset(ScriptDirectory.from_config(config).get_heads())
