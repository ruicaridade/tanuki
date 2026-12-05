from pydantic import AnyHttpUrl, JsonValue, SecretStr
from pydantic_settings import BaseSettings, SettingsConfigDict


class TanukiSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_", env_file=".env", extra="ignore")

    database_url: str
    aws_region: str | None = None
    harness_role_arn: str | None = None
    default_model_id: str = "global.anthropic.claude-sonnet-5-5"
    default_model_request_fields: dict[str, JsonValue] | None = None
    dream_model_id: str | None = None
    public_url: AnyHttpUrl | None = None
    secret_key: SecretStr | None = None
    worker_concurrency: int = 4
    worker_bot_concurrency: int = 2
    host: str = "127.0.0.1"
    port: int = 7434
