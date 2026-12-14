import tempfile
from pathlib import Path
from typing import Annotated

from pydantic import AnyHttpUrl, PositiveFloat, PositiveInt, SecretStr, field_validator
from pydantic_settings import BaseSettings, NoDecode, SettingsConfigDict


class TanukiSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_", env_file=".env", extra="ignore")

    database_url: str
    admin_emails: Annotated[tuple[str, ...], NoDecode] = ()
    version: str | None = None
    default_model_id: str | None = None
    turn_timeout: int = 900
    turn_request_limit: int = 50
    workspace_dir: Path = Path(tempfile.gettempdir()) / "tanuki-workspaces"
    public_url: AnyHttpUrl | None = None
    secret_key: SecretStr | None = None
    health_check_timeout: PositiveFloat = 0.4
    hop_limit: int = 4
    execution_concurrency: PositiveInt = 10
    archive_bucket: str | None = None
    archive_region: str | None = None
    archive_endpoint_url: str | None = None
    archive_after_days: PositiveInt = 30
    archive_batch_size: PositiveInt = 500
    archive_batches: PositiveInt = 20
    host: str = "127.0.0.1"
    port: int = 7434

    @field_validator("admin_emails", mode="before")
    @classmethod
    def read_admin_emails(cls, value: object) -> object:
        if not isinstance(value, str):
            return value

        return tuple(address.strip().lower() for address in value.split(",") if address.strip())
