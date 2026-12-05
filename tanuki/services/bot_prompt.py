from typing import override

from tanuki.lib.prompts import BOT_TEMPLATE, render
from tanuki.models.bot import Bot
from tanuki.proto.bot import BotPromptProtocol


class BotPromptService(BotPromptProtocol):
    @override
    async def compose_prompt(self, bot: Bot, context: str | None = None) -> str:
        return render(template=BOT_TEMPLATE, bot=bot, context=context)
