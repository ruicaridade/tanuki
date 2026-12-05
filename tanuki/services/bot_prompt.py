from typing import override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.prompts import BOT_TEMPLATE, render
from tanuki.models.bot import Bot
from tanuki.proto.instruction import BotPromptProtocol
from tanuki.queries import instruction as instructions


class BotPromptService(BotPromptProtocol):
    def __init__(self, db: AsyncSession) -> None:
        self.db = db

    @override
    async def compose_prompt(self, bot: Bot, context: str | None = None) -> str:
        fresh = await instructions.list_undreamt_instructions(db=self.db, bot=bot, until=utc_now())
        withdrawn = await instructions.list_withdrawn_instructions(db=self.db, bot=bot)

        return render(template=BOT_TEMPLATE, bot=bot, fresh=fresh, withdrawn=withdrawn, context=context)
