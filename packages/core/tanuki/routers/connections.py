from fastapi import APIRouter, Depends, Response, status

from tanuki.lib.dependencies import AdminUser, ConnectionDep, Database, get_admin_user
from tanuki.schema.connection import (
    ConnectionCreate,
    ConnectionDetail,
    ConnectionHandle,
    ConnectionListItem,
    ConnectionPatch,
    ConnectionTypeListItem,
    PluginHandle,
)
from tanuki.schema.error import ErrorDetail

router = APIRouter(
    prefix="/connections",
    tags=["connections"],
    dependencies=[Depends(get_admin_user)],
    responses={
        status.HTTP_401_UNAUTHORIZED: {"model": ErrorDetail},
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
    },
)


@router.get("/types")
async def list_connection_types(connections: ConnectionDep) -> list[ConnectionTypeListItem]:
    return connections.list_types()


@router.get("")
async def list_connections(connections: ConnectionDep, db: Database) -> list[ConnectionListItem]:
    found = await connections.list_connections()
    await db.commit()
    return found


@router.post(
    "",
    status_code=status.HTTP_201_CREATED,
    responses={
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_409_CONFLICT: {"model": ErrorDetail},
        status.HTTP_422_UNPROCESSABLE_CONTENT: {"model": ErrorDetail},
    },
)
async def create_connection(
    draft: ConnectionCreate, user: AdminUser, connections: ConnectionDep, db: Database
) -> ConnectionDetail:
    created = await connections.create_connection(draft=draft, created_by=user.id)
    await db.commit()
    return created


@router.post("/{plugin}/{name}/check", status_code=status.HTTP_204_NO_CONTENT)
async def check_connection(
    plugin: PluginHandle, name: ConnectionHandle, connections: ConnectionDep
) -> Response:
    await connections.check_connection(plugin=plugin, name=name)
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.get("/{plugin}/{name}", responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}})
async def read_connection(
    plugin: PluginHandle, name: ConnectionHandle, connections: ConnectionDep, db: Database
) -> ConnectionDetail:
    found = await connections.read_connection(plugin=plugin, name=name)
    await db.commit()
    return found


@router.patch(
    "/{plugin}/{name}",
    responses={
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_422_UNPROCESSABLE_CONTENT: {"model": ErrorDetail},
    },
)
async def update_connection(
    *,
    plugin: PluginHandle,
    name: ConnectionHandle,
    changes: ConnectionPatch,
    user: AdminUser,
    connections: ConnectionDep,
    db: Database,
) -> ConnectionDetail:
    updated = await connections.update_connection(
        plugin=plugin, name=name, changes=changes, updated_by=user.id
    )
    await db.commit()
    return updated


@router.delete(
    "/{plugin}/{name}",
    status_code=status.HTTP_204_NO_CONTENT,
    responses={
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_409_CONFLICT: {"model": ErrorDetail},
    },
)
async def delete_connection(
    plugin: PluginHandle, name: ConnectionHandle, user: AdminUser, connections: ConnectionDep, db: Database
) -> Response:
    await connections.delete_connection(plugin=plugin, name=name, deleted_by=user.id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)
