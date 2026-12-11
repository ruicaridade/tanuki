from collections.abc import Callable
from pathlib import Path
from typing import Annotated

from fastapi import APIRouter, Depends, Query, status
from fastapi.responses import HTMLResponse, RedirectResponse

from tanuki.lib.database import Database
from tanuki.lib.dependencies import AdminUser, BotRegistryDep, ConnectionDep, CurrentBot
from tanuki.lib.prompts import render, template_environment
from tanuki.plugins.github.errors import GithubOwnerMissingError
from tanuki.plugins.github.schema import GithubOwner
from tanuki.plugins.github.service import GithubSetupService
from tanuki.proto import BotRegistryProtocol, ConnectionManageProtocol
from tanuki.schema.error import ErrorDetail

TEMPLATE = template_environment(directory=Path(__file__).resolve().parent / "templates").get_template(
    "setup.html"
)

type SetupFactory = Callable[[ConnectionManageProtocol, BotRegistryProtocol], GithubSetupService]


def create_router(setup: SetupFactory, owner: Callable[[], str | None]) -> APIRouter:
    router = APIRouter(tags=["github"])

    def get_setup(connections: ConnectionDep, registry: BotRegistryDep) -> GithubSetupService:
        return setup(connections, registry)

    setup_dependency = Annotated[GithubSetupService, Depends(get_setup)]

    @router.get(
        "/bots/{name}/app",
        response_class=HTMLResponse,
        responses={
            status.HTTP_400_BAD_REQUEST: {"model": ErrorDetail},
            status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
            status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
            status.HTTP_503_SERVICE_UNAVAILABLE: {"model": ErrorDetail},
        },
    )
    async def start_setup(
        *,
        bot: CurrentBot,
        user: AdminUser,
        setups: setup_dependency,
        db: Database,
        account: Annotated[GithubOwner | None, Query(alias="owner")] = None,
        personal: bool = False,
    ) -> HTMLResponse:
        chosen = account or owner()

        if chosen is None:
            raise GithubOwnerMissingError

        detail = await setups.manifest(bot=bot, owner=chosen, personal=personal, user_id=user.id)
        await db.commit()
        return HTMLResponse(
            content=render(
                template=TEMPLATE,
                name=detail.manifest.name,
                owner=chosen,
                form_url=detail.form_url,
                manifest=detail.manifest.model_dump_json(),
            )
        )

    @router.get(
        "/apps/callback",
        response_class=RedirectResponse,
        status_code=status.HTTP_303_SEE_OTHER,
        responses={
            status.HTTP_400_BAD_REQUEST: {"model": ErrorDetail},
            status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
            status.HTTP_409_CONFLICT: {"model": ErrorDetail},
            status.HTTP_502_BAD_GATEWAY: {"model": ErrorDetail},
            status.HTTP_503_SERVICE_UNAVAILABLE: {"model": ErrorDetail},
        },
    )
    async def finish_setup(code: str, state: str, setups: setup_dependency, db: Database) -> RedirectResponse:
        install_url = await setups.finish(state=state, code=code)
        await db.commit()
        return RedirectResponse(url=install_url, status_code=status.HTTP_303_SEE_OTHER)

    return router
