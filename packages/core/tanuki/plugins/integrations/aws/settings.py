from typing import Annotated

from pydantic import Field
from pydantic_settings import BaseSettings, SettingsConfigDict

MINIMUM_SESSION_DURATION = 900
MAXIMUM_SESSION_DURATION = 3600


class AwsSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_AWS_", env_file=".env", extra="ignore")

    region: str | None = None
    max_session_duration: Annotated[int, Field(ge=MINIMUM_SESSION_DURATION, le=MAXIMUM_SESSION_DURATION)] = (
        MAXIMUM_SESSION_DURATION
    )
