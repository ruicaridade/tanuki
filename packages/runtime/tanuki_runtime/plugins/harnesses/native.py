from pathlib import Path

from pydantic import BaseModel
from tanuki_protocol.turns import HarnessMessage, HarnessResult, MessagePart, MessageRole, TurnUsage

from tanuki_runtime.app import Channel, HarnessPlugin
from tanuki_runtime.directory import directory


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
        if job.placement.workspace != "local":
            raise ValueError("Native commands need a local workspace")
        return await directory(root=self.root, session=job.session)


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
