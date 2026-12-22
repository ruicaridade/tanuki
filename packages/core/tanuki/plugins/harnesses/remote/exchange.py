import asyncio
from collections.abc import Generator
from contextlib import contextmanager
from dataclasses import dataclass, field

from tanuki.errors.base import HttpError
from tanuki.plugins.harnesses.remote.errors import LeaseClosedError, MessageConflictError
from tanuki.schema.mcp import McpRequest, McpResponse
from tanuki_protocol.runtime import Receipt, RuntimeEvent


@dataclass(frozen=True, eq=False, kw_only=True)
class Exchange[Message, Reply]:
    message: Message
    reply: asyncio.Future[Reply] = field(default_factory=lambda: asyncio.get_running_loop().create_future())

    def answer(self, reply: Reply) -> None:
        if not self.reply.done():
            self.reply.set_result(reply)

    def refuse(self, error: HttpError) -> None:
        if not self.reply.done():
            self.reply.set_exception(error)

    @contextmanager
    def answering(self) -> Generator[None]:
        try:
            yield
        except MessageConflictError as error:
            self.refuse(error=error)
        finally:
            self.refuse(error=LeaseClosedError())


class Report(Exchange[RuntimeEvent, Receipt]):
    pass


class Call(Exchange[McpRequest, McpResponse | None]):
    pass
