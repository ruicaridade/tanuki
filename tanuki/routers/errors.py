from fastapi import FastAPI, Request, status
from fastapi.responses import JSONResponse

from tanuki.errors.base import TanukiError
from tanuki.errors.bot import BotExistsError, BotNotFoundError, BotNotReadyError, BuiltinBotError
from tanuki.errors.harness import HarnessProvisionError
from tanuki.errors.instruction import InstructionNotFoundError
from tanuki.schema.error import ErrorDetail


def register_error_handlers(app: FastAPI) -> None:
    app.add_exception_handler(TanukiError, handle_error)


async def handle_error(_request: Request, error: Exception) -> JSONResponse:
    body = ErrorDetail(detail=str(error)).model_dump()
    return JSONResponse(status_code=_status_code(error=error), content=body)


def _status_code(error: Exception) -> int:
    match error:
        case BotNotFoundError() | InstructionNotFoundError():
            return status.HTTP_404_NOT_FOUND
        case BotExistsError() | BotNotReadyError():
            return status.HTTP_409_CONFLICT
        case BuiltinBotError():
            return status.HTTP_403_FORBIDDEN
        case HarnessProvisionError():
            return status.HTTP_502_BAD_GATEWAY
        case _:
            return status.HTTP_400_BAD_REQUEST
