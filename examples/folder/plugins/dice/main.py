# /// script
# requires-python = ">=3.12"
# dependencies = ["mcp==2.4.1", "uvicorn"]
# ///
import os
import random
from typing import Annotated

import uvicorn
from mcp.server import MCPServer
from pydantic import Field

server = MCPServer("dice")


@server.tool(description="Roll dice and add them up.")
def roll_dice(
    count: Annotated[int, Field(ge=1, le=100)] = 1,
    sides: Annotated[int, Field(ge=2, le=1000)] = 6,
) -> dict[str, int | list[int]]:
    rolls = [random.randint(1, sides) for _ in range(count)]
    return {"rolls": rolls, "total": sum(rolls)}


app = server.streamable_http_app(stateless_http=True, json_response=True)

if __name__ == "__main__":
    uvicorn.run(app, port=int(os.environ["PORT"]))
