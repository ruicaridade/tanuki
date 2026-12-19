from collections.abc import Mapping
from dataclasses import dataclass


@dataclass(frozen=True, kw_only=True)
class SkillLibrary:
    identity: str
    files: Mapping[str, bytes]
