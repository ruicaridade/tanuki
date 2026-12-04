from datetime import UTC, datetime, timedelta


def utc_now() -> datetime:
    return datetime.now(UTC)


def as_utc(moment: datetime) -> datetime:
    return moment.replace(tzinfo=UTC) if moment.tzinfo is None else moment.astimezone(UTC)


def last_scheduled_at(now: datetime, hour: int) -> datetime:
    scheduled = now.replace(hour=hour, minute=0, second=0, microsecond=0)
    return scheduled if now >= scheduled else scheduled - timedelta(days=1)
