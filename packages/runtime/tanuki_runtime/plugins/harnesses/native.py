from contextlib import AbstractAsyncContextManager
from pathlib import Path

from pydantic import BaseModel

from tanuki_protocol.isolation import Placement
from tanuki_protocol.turns import HarnessMessage, HarnessResult, MessagePart, MessageRole, TurnUsage
from tanuki_runtime.app import Channel
from tanuki_runtime.directory import directory
from tanuki_runtime.files import LocalFiles, share
from tanuki_runtime.plugins.harnesses.base import HarnessPlugin


class Usage(BaseModel):
    input_tokens: int = 0
    output_tokens: int = 0
    cache_read_input_tokens: int = 0
    cache_creation_input_tokens: int = 0

    def summary(self, requests: int, calls: int = 0) -> TurnUsage:
        return TurnUsage(
            requests=requests,
            input_tokens=self.input_tokens,
            output_tokens=self.output_tokens,
            cache_read_tokens=self.cache_read_input_tokens,
            cache_write_tokens=self.cache_creation_input_tokens,
            tool_calls=calls,
            cost_usd=None,
        )


class NativeHarness(HarnessPlugin):
    def __init__(self, root: Path) -> None:
        self.root = root

    async def workspace(self, channel: Channel) -> Path:
        job = channel.assignment
        if job.placement != Placement():
            raise ValueError("Native harnesses require a local environment and workspace")
        return await directory(root=self.root, session=job.session)

    def share(self, channel: Channel, folder: Path) -> AbstractAsyncContextManager[str]:
        files = LocalFiles(root=folder) if channel.assignment.workspace else None
        return share(channel=channel, files=files)


def result(
    *, texts: list[str], output: str, session: str, requests: int, usage: Usage, calls: int
) -> HarnessResult:
    return HarnessResult(
        output=output,
        state=session,
        messages=[
            HarnessMessage(role=MessageRole.REQUEST, parts=[MessagePart(text=text)], raw=text)
            for text in texts
        ]
        + [HarnessMessage(role=MessageRole.RESPONSE, parts=[MessagePart(text=output)], raw=output)],
        usage=usage.summary(requests=requests, calls=calls),
    )
