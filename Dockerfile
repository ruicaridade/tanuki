FROM ghcr.io/astral-sh/uv:0.13.9 AS uv

FROM --platform=$BUILDPLATFORM node:24-bookworm-slim AS dashboard

WORKDIR /dashboard/web
COPY tanuki/plugins/dashboard/web/package*.json ./
RUN --mount=type=cache,target=/root/.npm npm ci --no-fund --no-audit
COPY tanuki/plugins/dashboard/web/ ./
RUN npm run build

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
    uv sync --locked --no-install-project --all-extras

COPY --exclude=plugins/dashboard/web tanuki ./tanuki

RUN .venv/bin/python -m compileall -q --invalidation-mode unchecked-hash tanuki

RUN apt-get update \
    && apt-get install --yes --no-install-recommends libatomic1 \
    && mkdir /runtime-libs \
    && cp -L "$(dpkg -L libatomic1 | grep 'libatomic.so.1$')" /runtime-libs/ \
    && rm -rf /var/lib/apt/lists/*

FROM gcr.io/distroless/cc-debian13:nonroot

ENV PATH=/app/.venv/bin:$PATH \
    PYTHONPATH=/app \
    PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1

WORKDIR /app

COPY --from=builder /runtime-libs/ /usr/lib/
COPY --from=builder /python /python
COPY --from=builder /app/.venv ./.venv
COPY alembic.ini ./
COPY migrations ./migrations
COPY --from=builder /app/tanuki ./tanuki
COPY --from=dashboard /dashboard/dist ./tanuki/plugins/dashboard/dist

ENV TANUKI_HOST=0.0.0.0

EXPOSE 7434

ENTRYPOINT ["python", "-m", "tanuki.main"]
