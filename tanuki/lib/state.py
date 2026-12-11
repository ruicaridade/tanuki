from typing import Annotated, TypedDict, cast

from fastapi import Depends, Request

from tanuki.lib.runtime import TanukiRuntime


class TanukiState(TypedDict):
    runtime: TanukiRuntime


async def get_runtime(request: Request) -> TanukiRuntime:
    state = cast(TanukiState, request.scope["state"])
    return state["runtime"]


CurrentRuntime = Annotated[TanukiRuntime, Depends(get_runtime)]
