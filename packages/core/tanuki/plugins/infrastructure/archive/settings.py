from pydantic import PositiveInt
from pydantic_settings import BaseSettings, SettingsConfigDict


class ArchiveSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_ARCHIVE_", env_file=".env", extra="ignore")

    region: str | None = None
    endpoint_url: str | None = None
    after_days: PositiveInt = 30
    batch_size: PositiveInt = 500
    batches: PositiveInt = 20
