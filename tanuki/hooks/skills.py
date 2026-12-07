from typing import ClassVar

from tanuki.lib.plugin import HookContext, Plugin, hook
from tanuki.schema.events.base import Event
from tanuki.schema.events.tanuki import TanukiStarted


class SkillsPlugin(Plugin):
    name: ClassVar[str] = "skills"
    events: ClassVar[tuple[type[Event], ...]] = (TanukiStarted,)

    @hook(TanukiStarted)
    async def publish_skills(self, event: TanukiStarted, context: HookContext) -> None:
        if self.runtime.skill_store is not None:
            await self.runtime.skill_store.publish()
