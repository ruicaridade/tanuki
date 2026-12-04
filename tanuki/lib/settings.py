from pydantic_settings import BaseSettings, SettingsConfigDict


class ControllerSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_CONTROLLER_", env_file=".env", extra="ignore")

    database_url: str
    host: str = "127.0.0.1"
    port: int = 7434


class BotSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_BOT_", env_file=".env", extra="ignore")

    database_url: str
    model: str
    host: str = "127.0.0.1"
    port: int = 7435
