from fastapi import APIRouter, status

from tanuki.lib.database import Database
from tanuki.lib.dependencies import CurrentUser, IdentityDep
from tanuki.schema.error import ErrorDetail
from tanuki.schema.identity import UserDetail

router = APIRouter(prefix="/users", tags=["users"])


@router.get("/me", responses={status.HTTP_401_UNAUTHORIZED: {"model": ErrorDetail}})
async def read_me(user: CurrentUser, identities: IdentityDep, db: Database) -> UserDetail:
    await db.commit()
    return identities.detail(user=user)
