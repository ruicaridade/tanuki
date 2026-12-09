from typing import Annotated

from pydantic import AnyHttpUrl, Field, JsonValue, PositiveFloat, PositiveInt, SecretStr
from pydantic_settings import BaseSettings, SettingsConfigDict


class TanukiSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_", env_file=".env", extra="ignore")

    database_url: str
    version: str | None = None
    aws_region: str | None = None
    default_model_id: str = "global.anthropic.claude-sonnet-5-5"
    default_model_request_fields: dict[str, JsonValue] | None = None
    model_read_timeout: int = 900
    turn_timeout: int = 900
    turn_request_limit: int = 50
    code_interpreter_id: str = "aws.codeinterpreter.v1"
    sandbox_timeout: int = 3600
    public_url: AnyHttpUrl | None = None
    secret_key: SecretStr | None = None
    dispatch_concurrency: int = 8
    dispatch_poll_interval: PositiveFloat = 2
    retry_delays: Annotated[tuple[PositiveInt, ...], Field(min_length=1)] = (30, 120, 600)
    health_check_timeout: PositiveFloat = 0.4
    claim_lock_key: int = 7434003
    default_bot_concurrency: int = 2
    hop_limit: int = 4
    archive_bucket: str | None = None
    archive_region: str | None = None
    archive_endpoint_url: str | None = None
    archive_after_days: int = 30
    archive_batch_size: PositiveInt = 500
    archive_batches: PositiveInt = 20
    host: str = "127.0.0.1"
    port: int = 7434
