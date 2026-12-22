from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse

from tanuki.errors.base import HttpError
from tanuki.schema.error import ErrorDetail


def register_error_handlers(app: FastAPI) -> None:
    app.add_exception_handler(HttpError, handle_http_error)


async def handle_http_error(_request: Request, error: Exception) -> JSONResponse:
    if not isinstance(error, HttpError):
        raise error

    body = ErrorDetail(detail=error.detail).model_dump()
    return JSONResponse(status_code=error.status_code, content=body, headers=error.headers)
