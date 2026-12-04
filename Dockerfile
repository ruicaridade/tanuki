FROM ghcr.io/astral-sh/uv:0.13.9 AS uv

FROM debian:trixie-slim AS builder

COPY --from=uv /uv /bin/uv

ENV UV_COMPILE_BYTECODE=1 \
    UV_LINK_MODE=copy \
    UV_NO_DEV=1 \
    UV_PYTHON_DOWNLOADS=manual \
    UV_PYTHON_INSTALL_DIR=/python \
    UV_PYTHON_PREFERENCE=only-managed

WORKDIR /app

RUN --mount=type=cache,target=/root/.cache/uv \
    --mount=type=bind,source=.python-version,target=.python-version \
    uv python install

RUN --mount=type=cache,target=/root/.cache/uv \
    --mount=type=bind,source=.python-version,target=.python-version \
    --mount=type=bind,source=pyproject.toml,target=pyproject.toml \
    --mount=type=bind,source=uv.lock,target=uv.lock \
    uv sync --locked --no-install-project

COPY tanuki ./tanuki

RUN .venv/bin/python -m compileall -q --invalidation-mode unchecked-hash tanuki

FROM gcr.io/distroless/cc-debian13:nonroot AS runtime

ENV PATH=/app/.venv/bin:$PATH \
    PYTHONPATH=/app \
    PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1

WORKDIR /app

COPY --from=builder /python /python
COPY --from=builder /app/.venv ./.venv
COPY alembic.ini ./
COPY migrations ./migrations
COPY --from=builder /app/tanuki ./tanuki

FROM runtime AS controller

ENV TANUKI_CONTROLLER_HOST=0.0.0.0

EXPOSE 7434

ENTRYPOINT ["python", "-m", "tanuki.api.controller"]

FROM runtime AS bot

ENV TANUKI_BOT_HOST=0.0.0.0

EXPOSE 7435

ENTRYPOINT ["python", "-m", "tanuki.api.bot"]
