from typing import Annotated

from pydantic import PositiveFloat, PositiveInt, StringConstraints
from pydantic_settings import BaseSettings, SettingsConfigDict


class CodeInterpreterSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_CODE_INTERPRETER_", env_file=".env", extra="ignore")

    identifier: str = "aws.codeinterpreter.v1"
    workflow_code: bool = False
    public_name: Annotated[str, StringConstraints(pattern=r"^[a-zA-Z][a-zA-Z0-9_]{0,47}$")] = "tanuki_public"
    timeout: PositiveInt = 3600
    ready_timeout: PositiveFloat = 300
    ready_poll_interval: PositiveFloat = 5
