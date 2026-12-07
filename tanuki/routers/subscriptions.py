from uuid import UUID

from fastapi import APIRouter, Response, status

from tanuki.lib.database import Database
from tanuki.lib.dependencies import CurrentBot, SubscriptionDep
from tanuki.schema.error import ErrorDetail
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionDetail

router = APIRouter(prefix="/bots/{name}/subscriptions", tags=["subscriptions"])

API_ACTOR = "api"


@router.get("", responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}})
async def list_subscriptions(
    bot: CurrentBot, subscriptions: SubscriptionDep, db: Database
) -> list[SubscriptionDetail]:
    found = await subscriptions.list_subscriptions(bot=bot)
    await db.commit()
    return [SubscriptionDetail.model_validate(subscription) for subscription in found]


@router.post(
    "",
    status_code=status.HTTP_201_CREATED,
    responses={
        status.HTTP_400_BAD_REQUEST: {"model": ErrorDetail},
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)
async def create_subscription(
    bot: CurrentBot, draft: SubscriptionCreate, subscriptions: SubscriptionDep, db: Database
) -> SubscriptionDetail:
    created = await subscriptions.subscribe(bot=bot, draft=draft, created_by=API_ACTOR)
    await db.commit()
    return SubscriptionDetail.model_validate(created)


@router.delete(
    "/{subscription_id}",
    status_code=status.HTTP_204_NO_CONTENT,
    responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}},
)
async def delete_subscription(
    bot: CurrentBot, subscription_id: UUID, subscriptions: SubscriptionDep, db: Database
) -> Response:
    await subscriptions.unsubscribe(bot=bot, subscription_id=subscription_id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)
