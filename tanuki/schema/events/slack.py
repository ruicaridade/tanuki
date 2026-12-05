from typing import Literal

from tanuki.schema.base import Schema

DIRECT_CHANNEL = "im"


class SlackMessageEvent(Schema):
    type: Literal["slack.message"] = "slack.message"
    team_id: str
    channel_id: str
    channel_type: str | None
    ts: str
    thread_ts: str | None
    user_id: str | None
    author_is_bot: bool
    text: str

    @property
    def key(self) -> str:
        return f"{self.type}:{self.team_id}:{self.channel_id}:{self.ts}"

    @property
    def actor_id(self) -> str:
        return f"slack-{self.team_id}-{self.user_id or 'unknown'}"

    @property
    def thread_root(self) -> str | None:
        return self.thread_ts or (None if self.channel_type == DIRECT_CHANNEL else self.ts)

    @property
    def conversation_key(self) -> str:
        return ":".join(
            part for part in ("slack", self.team_id, self.channel_id, self.thread_root) if part is not None
        )
