from pydantic import PositiveInt
from pydantic_settings import BaseSettings, SettingsConfigDict


class CodeInterpreterSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_CODE_INTERPRETER_", env_file=".env", extra="ignore")

    identifier: str = "aws.codeinterpreter.v1"
    timeout: PositiveInt = 3600
