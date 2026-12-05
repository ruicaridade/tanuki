from typing import TYPE_CHECKING, Annotated, cast

from fastapi import Depends, Request

from tanuki.lib.database import DatabaseState
from tanuki.lib.settings import TanukiSettings

if TYPE_CHECKING:
    from slack_sdk.web.async_client import AsyncWebClient
    from types_aiobotocore_bedrock_agentcore import BedrockAgentCoreClient
    from types_aiobotocore_bedrock_agentcore_control import BedrockAgentCoreControlClient


class TanukiState(DatabaseState):
    settings: TanukiSettings
    harness_client: BedrockAgentCoreClient
    control_client: BedrockAgentCoreControlClient
    slack_client: AsyncWebClient


def get_tanuki_state(request: Request) -> TanukiState:
    return cast(TanukiState, request.scope["state"])


CurrentTanukiState = Annotated[TanukiState, Depends(get_tanuki_state)]
