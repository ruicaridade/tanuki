from typing import Annotated

from pydantic import Field
from pydantic_settings import BaseSettings, SettingsConfigDict


class TanukiSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_", env_file=".env", extra="ignore")

    database_url: str
    aws_region: str | None = None
    harness_role_arn: str | None = None
    default_model_id: str = "global.anthropic.claude-sonnet-5-5"
    dream_model_id: str | None = None
    dream_hour: Annotated[int, Field(ge=0, le=23)] = 3
    host: str = "127.0.0.1"
    port: int = 7434
