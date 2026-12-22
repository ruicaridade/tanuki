from pydantic import AnyHttpUrl

from tanuki.lib.secrets import SecretSeal
from tanuki.plugins.integrations.slack.errors import SlackNotConfiguredError


class SlackSetup:
    def __init__(
        self,
        *,
        public_url: AnyHttpUrl | None,
        secrets: SecretSeal,
    ) -> None:
        self.public_url = public_url
        self.secrets = secrets

    def url(self, path: str) -> str:
        if self.public_url is None:
            raise SlackNotConfiguredError

        return f"{str(self.public_url).rstrip('/')}{path}"

    def configured(self) -> bool:
        return self.public_url is not None and self.secrets.available()

    def require_configured(self) -> None:
        if not self.configured():
            raise SlackNotConfiguredError
