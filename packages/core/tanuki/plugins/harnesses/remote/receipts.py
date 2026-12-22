from collections import deque
from dataclasses import dataclass, field
from hashlib import sha256
from uuid import UUID

from tanuki.plugins.harnesses.remote.errors import MessageConflictError
from tanuki_protocol.runtime import Receipt, RuntimeEvent

FINAL_LIMIT = 256


def _digest(event: RuntimeEvent) -> bytes:
    return sha256(event.model_dump_json().encode()).digest()


class Receipts:
    def __init__(self) -> None:
        self._issued: list[tuple[bytes, Receipt]] = []

    def find(self, event: RuntimeEvent) -> Receipt | None:
        expected = len(self._issued) + 1

        if event.sequence == expected:
            return None

        if event.sequence > expected:
            raise MessageConflictError()

        digest, receipt = self._issued[event.sequence - 1]

        if digest != _digest(event=event):
            raise MessageConflictError()

        return receipt

    def add(self, event: RuntimeEvent, receipt: Receipt) -> None:
        self._issued.append((_digest(event=event), receipt))


@dataclass(frozen=True, kw_only=True)
class FinalReceipt:
    execution: UUID
    token: str = field(repr=False)
    digest: bytes
    receipt: Receipt


class FinalReceipts:
    def __init__(self) -> None:
        self._recent = deque[FinalReceipt](maxlen=FINAL_LIMIT)

    def find(self, execution: UUID, event: RuntimeEvent) -> FinalReceipt | None:
        if event.kind != "completed":
            return None

        digest = _digest(event=event)
        return next(
            (item for item in self._recent if item.execution == execution and item.digest == digest), None
        )

    def add(self, execution: UUID, token: str, event: RuntimeEvent, receipt: Receipt) -> None:
        self._recent.append(
            FinalReceipt(execution=execution, token=token, digest=_digest(event=event), receipt=receipt)
        )
