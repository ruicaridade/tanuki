from typing import Annotated, Protocol

from fastapi import APIRouter, Depends, Response, status
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.database import Database
from tanuki.lib.dependencies import AdminUser, CurrentBot, EventSinkDep, OwnedBot
from tanuki.lib.dependencies import get_current_user as authenticate
from tanuki.plugins.aws.schema import BotRoleDetail, BotRoleUpdate
from tanuki.plugins.aws.service import BotRoleService
from tanuki.schema.error import ErrorDetail
from tanuki.services.events import EventSink


class BotRoleServiceFactory(Protocol):
    def __call__(self, db: AsyncSession, events: EventSink) -> BotRoleService: ...


def create_router(services: BotRoleServiceFactory) -> APIRouter:
    router = APIRouter(
        tags=["aws"],
        dependencies=[Depends(authenticate)],
        responses={
            status.HTTP_401_UNAUTHORIZED: {"model": ErrorDetail},
            status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
            status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        },
    )

    def get_roles(db: Database, sink: EventSinkDep) -> BotRoleService:
        return services(db=db, events=sink)

    roles_dependency = Annotated[BotRoleService, Depends(get_roles)]

    @router.get("/bots/{name}/role")
    async def read_role(bot: OwnedBot, roles: roles_dependency, db: Database) -> BotRoleDetail:
        detail = await roles.get_role(bot=bot)
        await db.commit()
        return detail

    @router.put("/bots/{name}/role")
    async def assign_role(
        admin: AdminUser,
        bot: CurrentBot,
        assignment: BotRoleUpdate,
        roles: roles_dependency,
        db: Database,
    ) -> BotRoleDetail:
        detail = await roles.assign_role(bot=bot, assignment=assignment, assigned_by=admin.id)
        await db.commit()
        return detail

    @router.delete("/bots/{name}/role", status_code=status.HTTP_204_NO_CONTENT)
    async def remove_role(
        admin: AdminUser, bot: CurrentBot, roles: roles_dependency, db: Database
    ) -> Response:
        await roles.remove_role(bot=bot, removed_by=admin.id)
        await db.commit()
        return Response(status_code=status.HTTP_204_NO_CONTENT)

    return router
