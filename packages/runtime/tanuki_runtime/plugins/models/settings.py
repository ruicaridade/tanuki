from pydantic import PositiveInt
from pydantic_settings import BaseSettings, SettingsConfigDict


class BedrockSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_BEDROCK_", env_file=".env", extra="ignore")

    read_timeout: PositiveInt = 900
