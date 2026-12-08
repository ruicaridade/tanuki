from typing import Annotated, cast

from fastapi import Depends, Request

from tanuki.lib.database import DatabaseState
from tanuki.lib.runtime import TanukiRuntime


class TanukiState(DatabaseState):
    runtime: TanukiRuntime


def get_tanuki_state(request: Request) -> TanukiState:
    return cast(TanukiState, request.scope["state"])


CurrentTanukiState = Annotated[TanukiState, Depends(get_tanuki_state)]


def get_runtime(state: CurrentTanukiState) -> TanukiRuntime:
    return state["runtime"]


CurrentRuntime = Annotated[TanukiRuntime, Depends(get_runtime)]
