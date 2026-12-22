import secrets
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Annotated

from fastapi import APIRouter, Depends, Request, Response, status

from tanuki.errors.identity import McpAccessDeniedError, McpUnauthenticatedError, UnauthenticatedError
from tanuki.lib.dependencies import AccessDep, BotRegistryDep, ConnectionResolverDep, TurnToolsDep
from tanuki.lib.engine.checkpoints import Journal
from tanuki.lib.engine.events import EventSink
from tanuki.lib.mcp.server import handshake, respond
from tanuki.lib.memory import private_memory_actor
from tanuki.lib.state import CurrentTanuki, Database, EventSinkDep
from tanuki.lib.turns.participants import Participants
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.queries import checkpoint, control
from tanuki.queries import user as users
from tanuki.schema.events.api import McpCallCompleted, McpCallReceived
from tanuki.schema.mcp import McpError, McpRequest, McpResponse, McpResult
from tanuki.tools.base import ToolContext
from tanuki.tools.toolbox import BoundTool, ToolLimit

router = APIRouter()


@dataclass(frozen=True, kw_only=True)
class McpCaller:
    user: User
    bot: Bot
    limit: ToolLimit


async def get_caller(
    request: Request, *, tanuki: CurrentTanuki, db: Database, bots: BotRegistryDep, access: AccessDep
) -> McpCaller:
    if "origin" in request.headers:
        raise McpAccessDeniedError

    authorization = request.headers.get("authorization", "").encode()
    grants = [
        grant
        for grant in tanuki.settings.mcp_grants
        if secrets.compare_digest(authorization, f"Bearer {grant.token.get_secret_value()}".encode())
    ]

    if len(grants) != 1:
        raise McpUnauthenticatedError

    grant = grants[0]
    user = await users.find_user(db=db, user_id=grant.user_id)

    if user is None:
        raise UnauthenticatedError

    bot = await bots.get_bot(name=grant.bot)
    level = await access.level(bot=bot, user_id=user.id)
    policy = await control.find_control(db=db, bot_id=bot.id)

    if level is None or (policy is not None and policy.paused):
        raise McpAccessDeniedError

    return McpCaller(user=user, bot=bot, limit=ToolLimit(tools=grant.tools, level=level))


@router.post("/mcp", response_model=McpResponse, response_model_exclude_none=True)
async def mcp(
    message: McpRequest,
    caller: Annotated[McpCaller, Depends(get_caller)],
    *,
    db: Database,
    events: EventSinkDep,
    tools: TurnToolsDep,
    connections: ConnectionResolverDep,
) -> McpResponse | Response:
    if message.id is None:
        return Response(status_code=status.HTTP_202_ACCEPTED)

    if (ready := handshake(message=message)) is not None:
        return ready

    connected = await connections.unsealed(bot=caller.bot)
    context = ToolContext(
        bot=caller.bot,
        session_id=f"mcp:{caller.bot.id}:{caller.user.id}",
        actor_id=caller.user.actor_id,
        memory_actor_id=private_memory_actor("api", caller.user.actor_id),
        initiator_user_id=caller.user.id,
        participants=Participants(caller.user.id),
        origin=None,
        origin_plugin=None,
        connected=frozenset(connected),
        events=events,
    )

    async with tools.open(context=context, connected=connected, limit=caller.limit) as opened:
        if message.method == "tools/call":
            response = await _call(message=message, caller=caller, tools=opened.tools, events=events)
        else:
            response = await respond(request=message, tools=opened.tools, journal=None)

    await db.commit()
    return response


async def _call(
    message: McpRequest, caller: McpCaller, tools: Mapping[str, BoundTool], events: EventSink
) -> McpResponse:
    name = message.params.get("name")

    if not isinstance(name, str) or name not in tools:
        return McpResponse(id=message.id, error=McpError(code=-32602, message="Unknown tool"))

    received = McpCallReceived(bot_id=caller.bot.id, user_id=caller.user.id, tool=name)
    await events.emit(event=received)
    events.cause = received

    journal = Journal(db=events.db, request_id=received.id, commit=events.db.commit)
    response = await respond(request=message, tools=tools, journal=journal)
    failed = response.error is not None or (
        isinstance(response.result, McpResult) and response.result.is_error
    )

    await checkpoint.delete_checkpoints(db=events.db, request_id=received.id)
    await events.emit(
        event=McpCallCompleted(
            bot_id=caller.bot.id, user_id=caller.user.id, request_id=received.id, failed=failed
        )
    )
    return response
