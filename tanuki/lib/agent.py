from typing import Annotated, cast

from fastapi import Depends, Request
from pydantic_ai import Agent

from tanuki.lib.database import DatabaseState


class BotState(DatabaseState):
    agent: Agent[None, str]


def create_agent(model: str) -> Agent[None, str]:
    return Agent(model, defer_model_check=True)


def get_agent(request: Request) -> Agent[None, str]:
    state = cast(BotState, request.scope["state"])
    return state["agent"]


BotAgent = Annotated[Agent[None, str], Depends(get_agent)]
