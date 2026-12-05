from tanuki.schema.delivery import EventSilence
from tanuki.tools.base import Tool, describe


class EventTool(Tool):
    @describe(
        "Stay silent instead of replying, when the message isn't meant for you or needs nothing from you. "
        "Write no reply text when you call it."
    )
    async def stay_silent(self) -> EventSilence:
        return EventSilence(silent=True)
