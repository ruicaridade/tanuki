import secrets

from fastapi import APIRouter, Request, Response

from tanuki.errors.identity import UnauthenticatedError
from tanuki.lib.checkpoints import TurnJournal
from tanuki.lib.dependencies import AccessDep, BotRegistryDep, ConnectionResolverDep, CoreToolsDep
from tanuki.lib.mcp import respond
from tanuki.lib.memory import private_memory_actor
from tanuki.lib.state import CurrentRuntime, Database, EventSinkDep
from tanuki.queries import checkpoint, control
from tanuki.queries import user as users
from tanuki.schema.control import ControlUpdate
from tanuki.schema.events.api import McpCallCompleted, McpCallReceived
from tanuki.schema.mcp import McpError, McpRequest, McpResponse, McpResult
from tanuki.tools.base import ToolContext
from tanuki.tools.toolbox import ToolRegistry

router = APIRouter()
PROTOCOLS = ("2025-11-25", "2025-06-18", "2025-03-26")


def handshake(message: McpRequest) -> McpResponse | Response | None:
    if message.id is None:
        return Response(status_code=202)
    if message.method == "initialize":
        version = message.params.get("protocolVersion")
        return McpResponse(
            id=message.id,
            result={
                "protocolVersion": version if version in PROTOCOLS else PROTOCOLS[0],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "tanuki", "version": "1.0"},
            },
        )
    if message.method == "ping":
        return McpResponse(id=message.id, result={})
    return None


@router.post("/mcp", response_model=McpResponse, response_model_exclude_none=True)
async def mcp(
    request: Request,
    message: McpRequest,
    *,
    runtime: CurrentRuntime,
    db: Database,
    events: EventSinkDep,
    bots: BotRegistryDep,
    access: AccessDep,
    tools: CoreToolsDep,
    connections: ConnectionResolverDep,
) -> McpResponse | Response:
    if "origin" in request.headers:
        return Response(status_code=403)
    authorization = request.headers.get("authorization", "").encode()
    grants = [
        grant
        for grant in runtime.settings.mcp_grants
        if secrets.compare_digest(authorization, f"Bearer {grant.token.get_secret_value()}".encode())
    ]
    if len(grants) != 1:
        return Response(status_code=401, headers={"WWW-Authenticate": "Bearer"})

    grant = grants[0]
    user = await users.find_user(db=db, user_id=grant.user_id)
    if user is None:
        raise UnauthenticatedError
    bot = await bots.get_bot(name=grant.bot)
    level = await access.level(bot=bot, user_id=user.id)
    policy = await control.find_control(db=db, bot_id=bot.id)
    if level is None or (policy is not None and policy.paused):
        return Response(status_code=403)
    ready = handshake(message=message)
    if ready is not None:
        return ready

    connected = await connections.unsealed(bot=bot)
    context = ToolContext(
        bot=bot,
        session_id=f"mcp:{bot.id}:{user.id}",
        actor_id=user.actor_id,
        memory_actor_id=private_memory_actor("api", user.actor_id),
        initiator_user_id=user.id,
        participants=[user.id],
        origin=None,
        origin_plugin=None,
        connected=frozenset(connected),
        events=events,
    )

    async with runtime.plugin_registry.open_turn(db=db, context=context, connected=connected) as (
        plugins,
        turns,
    ):
        available = await ToolRegistry(context=context, access=access).bind(
            connected=connected,
            tools=tools,
            plugins=plugins,
            turns=turns,
            grant=grant.tools,
            level=level,
            policy=ControlUpdate.model_validate(policy, from_attributes=True) if policy else ControlUpdate(),
        )
        journal = None
        if message.method == "tools/call":
            name = message.params.get("name")
            if not isinstance(name, str) or name not in available:
                return McpResponse(id=message.id, error=McpError(code=-32602, message="Unknown tool"))
            received = McpCallReceived(bot_id=bot.id, user_id=user.id, tool=name)
            await events.emit(event=received)
            events.cause = received
            journal = TurnJournal(db=db, request_id=received.id, commit=db.commit)

        response = await respond(request=message, tools=available, journal=journal)
        if journal is not None:
            await checkpoint.delete_checkpoints(db=db, request_id=journal.request_id)
            await events.emit(
                event=McpCallCompleted(
                    bot_id=bot.id,
                    user_id=user.id,
                    request_id=journal.request_id,
                    failed=response.error is not None
                    or (isinstance(response.result, McpResult) and response.result.is_error),
                )
            )
    await db.commit()
    return response
