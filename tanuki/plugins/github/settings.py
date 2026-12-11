from pydantic import PositiveFloat
from pydantic_settings import BaseSettings, SettingsConfigDict


class GithubSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_GITHUB_", env_file=".env", extra="ignore")

    owner: str | None = None
    api_url: str = "https://api.github.com"
    graphql_url: str = "https://api.github.com/graphql"
    web_url: str = "https://github.com"
    mcp_url: str | None = "https://api.githubcopilot.com/mcp/readonly"
    mcp_toolsets: str = "repos,issues,pull_requests,actions"
    timeout: PositiveFloat = 30
