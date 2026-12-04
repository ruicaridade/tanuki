import logging
from datetime import datetime
from typing import override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.dream import DreamSynthesisError
from tanuki.lib.clock import as_utc, utc_now
from tanuki.models.bot import Bot
from tanuki.models.instruction import Instruction
from tanuki.proto.instruction import BotDreamProtocol, DreamSynthesisProtocol
from tanuki.queries import bot as bots
from tanuki.queries import instruction as instructions
from tanuki.schema.instruction import InstructionUrgency, ScoredInstruction

URGENCY_POINTS = {
    InstructionUrgency.LOW: 1.0,
    InstructionUrgency.NORMAL: 3.0,
    InstructionUrgency.HIGH: 9.0,
}
RECENCY_HALF_LIFE_DAYS = 30.0
SECONDS_PER_DAY = 86400.0

logger = logging.getLogger(__name__)


class DreamService(BotDreamProtocol):
    def __init__(self, db: AsyncSession, synthesizer: DreamSynthesisProtocol) -> None:
        self.db = db
        self.synthesizer = synthesizer

    @override
    async def dream(self, scheduled_at: datetime) -> None:
        for bot in await bots.list_bots_due_for_dream(db=self.db, before=scheduled_at):
            await self._dream_bot(bot=bot, now=utc_now())

    async def _dream_bot(self, bot: Bot, now: datetime) -> None:
        fresh = await instructions.list_undreamt_instructions(db=self.db, bot=bot, until=now)
        withdrawn = await instructions.list_withdrawn_instructions(db=self.db, bot=bot)

        if not fresh and not withdrawn:
            await bots.update_bot_dream(db=self.db, bot=bot, instructions=bot.instructions, dreamed_at=now)
            return

        if withdrawn:
            standing = None
            considered = await instructions.list_active_instructions(db=self.db, bot=bot, until=now)
        else:
            standing = bot.instructions
            considered = fresh

        scored = [_score(instruction=instruction, now=now) for instruction in considered]

        try:
            dream = await self.synthesizer.synthesize(bot=bot, standing=standing, instructions=scored)
        except DreamSynthesisError as error:
            logger.warning("bot dream failed", extra={"bot": bot.name, "reason": error.reason})
            return

        for resolution in dream.resolutions:
            logger.info(
                "bot dream resolved a contradiction", extra={"bot": bot.name, "resolution": resolution}
            )

        await bots.update_bot_dream(
            db=self.db, bot=bot, instructions=dream.instructions or None, dreamed_at=now
        )


def _score(instruction: Instruction, now: datetime) -> ScoredInstruction:
    age_days = max((now - as_utc(moment=instruction.created_at)).total_seconds(), 0.0) / SECONDS_PER_DAY
    recency = 0.5 ** (age_days / RECENCY_HALF_LIFE_DAYS)
    return ScoredInstruction(
        summary=instruction.summary,
        urgency=instruction.urgency,
        created_at=instruction.created_at,
        score=round(URGENCY_POINTS[instruction.urgency] * recency, 2),
    )
