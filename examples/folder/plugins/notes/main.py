# /// script
# requires-python = ">=3.12"
# dependencies = ["mcp==2.4.1", "psycopg[binary]==3.3.11", "uvicorn"]
# ///
import base64
import json
import os
from typing import Annotated, Any
from uuid import uuid4

import psycopg
import uvicorn
from mcp.server import MCPServer
from mcp.server.mcpserver import Context
from psycopg.rows import dict_row
from pydantic import Field
from starlette.requests import Request
from starlette.responses import JSONResponse

LISTED = 50

server = MCPServer("notes")


async def run(statement: str, values: tuple[Any, ...]) -> list[dict[str, Any]]:
    url = os.environ["DATABASE_URL"]

    async with await psycopg.AsyncConnection.connect(url, row_factory=dict_row) as connection:
        cursor = await connection.execute(statement, values)
        return await cursor.fetchall() if cursor.description else []


async def find_notes(bot_id: str) -> list[dict[str, str]]:
    notes = await run(
        "SELECT id, text, created_at FROM notes WHERE bot_id = %s ORDER BY created_at DESC LIMIT %s",
        (bot_id, LISTED),
    )
    return [
        {"id": str(note["id"]), "text": note["text"], "created_at": note["created_at"].isoformat()}
        for note in notes
    ]


def tanuki(context: Context) -> dict[str, Any]:
    return context.request_context.meta["tanuki/context"]


@server.tool()
async def take_note(
    context: Context,
    text: Annotated[str, Field(min_length=1, max_length=1000, pattern=r"^[^\x00]*$")],
) -> str:
    call = tanuki(context)
    await run(
        "INSERT INTO notes (id, bot_id, text) VALUES (%s, %s, %s) ON CONFLICT (id) DO NOTHING",
        (call.get("operation_id") or uuid4(), call["bot"]["id"], text),
    )
    return "Noted."


@server.tool()
async def list_notes(context: Context) -> list[dict[str, str]]:
    return await find_notes(tanuki(context)["bot"]["id"])


@server.custom_route("/request", methods=["POST"])
async def answer_request(request: Request) -> JSONResponse:
    asked = await request.json()
    body = json.dumps(await find_notes(asked["bot"]["id"])).encode()
    return JSONResponse(
        {
            "status": 200,
            "headers": [["content-type", "application/json"]],
            "body_base64": base64.b64encode(body).decode(),
        }
    )


@server.custom_route("/hook", methods=["POST"])
async def delete_notes(request: Request) -> JSONResponse:
    call = await request.json()
    await run("DELETE FROM notes WHERE bot_id = %s", (call["event"]["data"]["bot_id"],))
    return JSONResponse({"events": []})


app = server.streamable_http_app(stateless_http=True, json_response=True)

if __name__ == "__main__":
    uvicorn.run(app, port=int(os.environ["PORT"]))
