from abc import ABC, abstractmethod
from collections.abc import Sequence
from dataclasses import dataclass, field
from typing import TYPE_CHECKING, ClassVar

from pydantic import SecretStr

from tanuki.plugin.base import Plugin
from tanuki.schema.harness import HarnessResult
from tanuki_protocol.runtime import HarnessKind

if TYPE_CHECKING:
    from tanuki.lib.turns.harness import HarnessTurn
from tanuki.schema.bot import BotModelAlternative


class RuntimePlugin(Plugin, ABC):
    worker_harness: ClassVar[HarnessKind | None] = None

    @property
    def worker_tokens(self) -> tuple[SecretStr, ...]:
        return ()

    @abstractmethod
    def models(self) -> Sequence[ModelChoice]: ...

    @abstractmethod
    async def dispatch(self, turn: HarnessTurn) -> HarnessResult: ...

    async def drain(self) -> None:
        return


@dataclass(frozen=True)
class ModelChoice:
    model_id: str
    name: str
    summary: str
    best_for: str
    alternatives: tuple[BotModelAlternative, ...]
    deprecated: bool = field(default=False, kw_only=True)
