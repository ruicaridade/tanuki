from pydantic import PositiveFloat, PositiveInt
from pydantic_settings import BaseSettings, SettingsConfigDict


class BrowserSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_BROWSER_", env_file=".env", extra="ignore")

    identifier: str = "aws.browser.v1"
    timeout: int = 3600
    action_timeout: PositiveFloat = 15
    navigation_timeout: PositiveFloat = 30
    snapshot_limit: PositiveInt = 40_000
