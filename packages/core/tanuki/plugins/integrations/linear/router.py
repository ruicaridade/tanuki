from uuid import UUID

from fastapi import APIRouter, Response, status
from sqlalchemy.exc import NoResultFound

from tanuki.lib.avatars import avatar_digest, render_avatar
from tanuki.lib.dependencies import Database
from tanuki.plugins.integrations.linear.errors import LinearAvatarNotFoundError
from tanuki.queries import bot as bots
from tanuki.schema.error import ErrorDetail

AVATAR_SIZE = 256
AVATAR_MEDIA_TYPE = "image/png"
IMMUTABLE = "public, max-age=31536000, immutable"


def avatar_path(bot_id: UUID, digest: str) -> str:
    return f"/avatars/{bot_id}/{digest}.png"


def create_router() -> APIRouter:
    router = APIRouter(tags=["linear"])

    @router.get(
        "/avatars/{bot_id}/{digest}.png",
        response_class=Response,
        responses={
            status.HTTP_200_OK: {"content": {AVATAR_MEDIA_TYPE: {}}},
            status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        },
    )
    async def read_avatar(bot_id: UUID, digest: str, db: Database) -> Response:
        try:
            bot = await bots.get_bot_by_id(db=db, bot_id=bot_id)
        except NoResultFound as error:
            raise LinearAvatarNotFoundError from error

        if avatar_digest(avatar=bot.avatar) != digest:
            raise LinearAvatarNotFoundError

        image = await render_avatar(avatar=bot.avatar, size=AVATAR_SIZE)
        return Response(content=image, media_type=AVATAR_MEDIA_TYPE, headers={"Cache-Control": IMMUTABLE})

    return router
