from uuid import UUID

from fastapi import status

from tanuki.errors.base import HttpError


class SubscriptionNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, subscription_id: UUID) -> None:
        super().__init__(detail=f"no subscription {subscription_id} belongs to you")
        self.subscription_id = subscription_id


class SubscriptionTypeError(HttpError):
    status_code = status.HTTP_400_BAD_REQUEST

    def __init__(self, event_type: str, known: list[str]) -> None:
        super().__init__(detail=f"you can't subscribe to {event_type!r}; use one of {known}")
        self.event_type = event_type


class SubscriptionRefusedError(HttpError):
    status_code = status.HTTP_403_FORBIDDEN

    def __init__(self, reason: str) -> None:
        super().__init__(detail=f"the subscription was refused: {reason}")
        self.reason = reason
