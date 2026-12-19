from collections.abc import Mapping
from enum import StrEnum

from pydantic import BaseModel, ConfigDict


class Schema(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")


def describe_choices[Choice: StrEnum](choices: Mapping[Choice, str]) -> str:
    return "; ".join(f"{choice}: {description}" for choice, description in choices.items())
