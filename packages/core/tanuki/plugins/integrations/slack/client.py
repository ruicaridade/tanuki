import logging

from aiohttp import ClientSession
from slack_sdk.http_retry.builtin_async_handlers import (
    AsyncConnectionErrorRetryHandler,
    AsyncRateLimitErrorRetryHandler,
)
from slack_sdk.web.async_client import AsyncWebClient

from tanuki.plugins.integrations.slack.api import SDK_LOGGER

SLACK_RETRIES = 2


def create_slack_client(session: ClientSession) -> AsyncWebClient:
    return AsyncWebClient(
        session=session,
        logger=logging.getLogger(SDK_LOGGER),
        retry_handlers=[
            AsyncConnectionErrorRetryHandler(max_retry_count=SLACK_RETRIES),
            AsyncRateLimitErrorRetryHandler(max_retry_count=SLACK_RETRIES),
        ],
    )
