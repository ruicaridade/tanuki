from tanuki.schema.turn import TurnSilence
from tanuki.tools.base import Tool, ToolScope, tool


class EventTool(Tool):
    @tool(
        "Stay silent instead of replying, when the message isn't meant for you or needs nothing from you. "
        "Write no reply text when you call it.",
        scope=ToolScope.EVENT,
    )
    async def stay_silent(self) -> TurnSilence:
        return TurnSilence(silent=True)
