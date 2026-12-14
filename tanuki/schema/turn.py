import re
import unicodedata
from decimal import Decimal

from tanuki.schema.base import Schema

SILENT_REPLY = "NO_REPLY"
SILENT_MARKERS = frozenset({"[SILENT]", "SILENT", "NO_REPLY", "NO REPLY"})
MARKER_LENGTH_CAP = 64


class TurnInput(Schema):
    context: str
    text: str
    steerable: bool = True


class TurnUsage(Schema):
    requests: int
    input_tokens: int
    cache_read_tokens: int
    cache_write_tokens: int
    output_tokens: int
    cost_usd: Decimal | None
    tool_calls: int = 0


class TurnReply(Schema):
    text: str
    silent: bool
    usage: TurnUsage


def parse_turn_reply(text: str, usage: TurnUsage) -> TurnReply:
    if is_silent_reply(text=text):
        return TurnReply(text="", silent=True, usage=usage)

    head, _, tail = text.rstrip().rpartition("\n")

    if head.strip() and is_silent_reply(text=tail):
        return TurnReply(text=head.rstrip(), silent=False, usage=usage)

    return TurnReply(text=text, silent=False, usage=usage)


def is_silent_reply(text: str) -> bool:
    stripped = text.strip()

    if not 0 < len(stripped) <= MARKER_LENGTH_CAP:
        return False

    return any(
        _canonical(text=candidate) in SILENT_MARKERS
        for candidate in (stripped, _strip_edge_punctuation(text=stripped))
    )


def _canonical(text: str) -> str:
    visible = "".join(character for character in text if unicodedata.category(character) != "Cf")
    collapsed = " ".join(visible.strip().upper().split())
    return re.sub(r"\s+\]", "]", re.sub(r"\[\s+", "[", collapsed))


def _strip_edge_punctuation(text: str) -> str:
    start, end = 0, len(text)

    while start < end and _is_edge_punctuation(character=text[start]):
        start += 1

    while end > start and _is_edge_punctuation(character=text[end - 1]):
        end -= 1

    return text[start:end].strip()


def _is_edge_punctuation(character: str) -> bool:
    return character not in "[]" and unicodedata.category(character).startswith("P")
