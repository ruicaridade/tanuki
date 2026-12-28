ARG RELEASED_TANUKI=tanuki
ARG RELEASED_WORKER=worker


FROM scratch AS own


FROM node:24-trixie-slim@sha256:fc3d17e5f2086c620cceb5410af6a7b1e44e6e3079865fbd991101784c896fe6 AS dashboard-tools
WORKDIR /source
COPY crates/features/dashboard/web/package.json crates/features/dashboard/web/package-lock.json crates/features/dashboard/web/
RUN npm ci --ignore-scripts --no-audit --no-fund --prefix crates/features/dashboard/web
COPY crates/features crates/features
COPY plugins plugins


FROM dashboard-tools AS dashboard
RUN npm run --prefix crates/features/dashboard/web build


FROM rust:1.99.1-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS sources
ARG LTO=false
ARG OPTIMIZATION=3
ENV CARGO_PROFILE_RELEASE_LTO=$LTO CARGO_PROFILE_RELEASE_OPT_LEVEL=$OPTIMIZATION
RUN apt-get update \
  && apt-get install --yes --no-install-recommends cmake g++ make pkg-config \
  && rm --recursive /var/lib/apt/lists/*
WORKDIR /source
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates crates
COPY examples examples
COPY deploy/docker/distrust-cache deploy/docker/plugin-programs /usr/local/bin/


FROM sources AS binaries
ENV SQLX_OFFLINE=true
COPY --from=dashboard /source/crates/features crates/features
COPY --from=dashboard /source/plugins plugins
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/source/target,sharing=locked \
  distrust-cache \
  && programs=$(plugin-programs) \
  && cargo build --release --locked --package tanuki-server --package tanuki-computer --package tanuki-kubernetes --package tanuki-docker \
    --package tanuki-plugin-host $(printf -- '--package %s ' $programs) \
  && mkdir /binaries \
  && cp target/release/tanuki target/release/tanuki-worker target/release/tanuki-computer target/release/tanuki-kubernetes \
    target/release/tanuki-docker target/release/tanuki-plugins $(printf 'target/release/%s ' $programs) /binaries/


FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS manifests
WORKDIR /source
COPY plugins plugins
COPY deploy/docker/plugin-programs /usr/local/bin/
RUN for manifest in plugins/*/*/plugin.json; do \
    folder=$(dirname "$manifest") && plugin=/plugins/$(basename "$folder") \
      && mkdir --parents "$plugin" \
      && cp --recursive "$manifest" $(find "$folder" -maxdepth 1 "(" -name skills -o -name migrations ")") "$plugin/" || exit 1; \
  done
RUN --mount=type=bind,from=binaries,source=/binaries,target=/binaries \
  mkdir /programs && cd /binaries && cp tanuki-plugins $(cd /source && plugin-programs) /programs/


FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS tanuki
RUN apt-get update \
  && apt-get install --yes --no-install-recommends ca-certificates \
  && rm --recursive /var/lib/apt/lists/*
COPY --from=binaries /binaries/tanuki /binaries/tanuki-worker /usr/local/bin/
COPY --from=manifests /plugins /usr/share/tanuki/plugins
ENV TANUKI_BUNDLED_PLUGINS=/usr/share/tanuki/plugins
USER 65532:65532
CMD ["tanuki"]


FROM node:24-trixie-slim@sha256:fc3d17e5f2086c620cceb5410af6a7b1e44e6e3079865fbd991101784c896fe6 AS plugins
RUN apt-get update \
  && apt-get install --yes --no-install-recommends ca-certificates python3 \
  && rm --recursive /var/lib/apt/lists/*
COPY --from=ghcr.io/astral-sh/uv:0.9@sha256:538e0b39736e7feae937a65983e49d2ab75e1559d35041f9878b7b7e51de91e4 /uv /uvx /usr/local/bin/
COPY --from=manifests /programs /usr/local/bin/
COPY --from=manifests /plugins /usr/share/tanuki/plugins
RUN install --directory --owner=65532 --group=65532 --mode=700 /data
ENV HOME=/data TANUKI_BUNDLED_PLUGINS=/usr/share/tanuki/plugins
USER 65532:65532
CMD ["tanuki-plugins"]


FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS kubernetes
COPY --from=binaries /binaries/tanuki-kubernetes /usr/local/bin/
USER 65532:65532
CMD ["tanuki-kubernetes"]


FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS docker
RUN apt-get update \
  && apt-get install --yes --no-install-recommends iproute2 nftables \
  && rm --recursive /var/lib/apt/lists/*
COPY deploy/compose /compose
COPY --from=binaries /binaries/tanuki-docker /usr/local/bin/
ENTRYPOINT ["tanuki-docker"]


FROM node:24-trixie-slim@sha256:fc3d17e5f2086c620cceb5410af6a7b1e44e6e3079865fbd991101784c896fe6 AS codex
ARG CODEX_VERSION=0.180.0
RUN npm install --global --ignore-scripts --no-audit --no-fund "@openai/codex@$CODEX_VERSION" \
  && cp "$(find "$(npm root --global)/@openai/codex" -path '*/vendor/*/bin/codex' -type f)" /usr/local/bin/codex
ADD --chmod=644 --checksum=sha256:d17f227e4df5da1600391338865ce0f3055211760a36688f816941d58232d8dc \
  https://raw.githubusercontent.com/openai/codex/rust-v$CODEX_VERSION/LICENSE /licenses/
ADD --chmod=644 --checksum=sha256:9d71575ecfd9a843fc1677b0efb08053c6ba9fd686a0de1a6f5382fd3c220915 \
  https://raw.githubusercontent.com/openai/codex/rust-v$CODEX_VERSION/NOTICE /licenses/


FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS worker
RUN apt-get update \
  && apt-get install --yes --no-install-recommends ca-certificates nftables \
  && rm --recursive /var/lib/apt/lists/*
COPY --from=codex /licenses/ /usr/share/doc/codex/
COPY --from=codex /usr/local/bin/codex /usr/local/bin/
COPY deploy/docker/confined /usr/local/bin/
COPY --from=binaries /binaries/tanuki-worker /usr/local/bin/
RUN install --directory --owner=65532 --group=65532 --mode=700 /data
USER 65532:65532
CMD ["tanuki-worker"]


FROM node:24-trixie-slim@sha256:fc3d17e5f2086c620cceb5410af6a7b1e44e6e3079865fbd991101784c896fe6 AS tools
RUN apt-get update \
  && apt-get install --yes --no-install-recommends \
    build-essential ca-certificates curl fd-find file fonts-liberation fonts-noto-cjk git gnupg \
    imagemagick jq less openssh-client pandoc patch poppler-utils postgresql-client procps python3 \
    python3-pip python3-venv ripgrep rsync sqlite3 tree unzip xz-utils zip \
  && pip install --break-system-packages --no-cache-dir \
    beautifulsoup4 lxml matplotlib openpyxl pandas pillow pypdf python-docx python-pptx requests \
  && ln --symbolic /usr/bin/fdfind /usr/local/bin/fd \
  && usermod --login bot --home /home/bot --move-home node \
  && groupmod --new-name bot node \
  && rm --recursive --force /var/lib/apt/lists/* /root/.cache /tmp/*
COPY --from=ghcr.io/astral-sh/uv:0.9@sha256:538e0b39736e7feae937a65983e49d2ab75e1559d35041f9878b7b7e51de91e4 /uv /uvx /usr/local/bin/
ENV HOME=/home/bot \
  PATH=/home/bot/.local/bin:/usr/local/bin:/usr/bin:/bin \
  LANG=C.UTF-8 \
  NODE_PATH=/usr/local/lib/node_modules \
  NPM_CONFIG_PREFIX=/home/bot/.local \
  NPM_CONFIG_UPDATE_NOTIFIER=false \
  PIP_BREAK_SYSTEM_PACKAGES=1 \
  PIP_USER=1
WORKDIR /home/bot
ENTRYPOINT ["tanuki-computer"]


FROM tools AS tools-with-browser
ARG PLAYWRIGHT_VERSION=1.66.1
ENV PLAYWRIGHT_BROWSERS_PATH=/opt/browsers
RUN export HOME=/root NPM_CONFIG_PREFIX=/usr/local PIP_USER=0 \
  && npm install --global --no-audit --no-fund "playwright@$PLAYWRIGHT_VERSION" \
  && playwright install --with-deps --only-shell chromium \
  && pip install --no-cache-dir "playwright==$PLAYWRIGHT_VERSION" \
  && ln --symbolic --force "$(command -v node)" \
    "$(python3 -c 'import playwright, os; print(os.path.dirname(playwright.__file__))')/driver/node" \
  && ln --symbolic "$(find /opt/browsers -name 'chrome-headless-shell' -type f)" /usr/local/bin/chromium \
  && npm cache clean --force \
  && rm --recursive --force /var/lib/apt/lists/* /root/.cache /tmp/*


FROM tools AS computer-slim
COPY --from=binaries /binaries/tanuki-computer /usr/local/bin/
USER 1000:1000


FROM tools-with-browser AS computer
COPY --from=binaries /binaries/tanuki-computer /usr/local/bin/
USER 1000:1000


FROM sources AS own-sources
COPY plugins plugins
COPY --from=own / plugins/own/
COPY deploy/docker/link-own-plugins /usr/local/bin/
RUN --mount=type=cache,target=/usr/local/cargo/registry link-own-plugins


FROM scratch AS own-lock
COPY --from=own-sources /source/Cargo.lock /


FROM dashboard-tools AS own-dashboard
COPY --from=own-sources /source/plugins/own plugins/own
RUN for lock in plugins/own/*/package-lock.json; do \
    test ! -f "$lock" || npm ci --ignore-scripts --no-audit --no-fund --prefix "$(dirname "$lock")" || exit 1; \
  done \
  && npm run --prefix crates/features/dashboard/web build \
  && rm -rf plugins/own/*/node_modules


FROM postgres:19-trixie@sha256:a3b48114862b375a73475637947e96ac529f8833eb805f85e9b3c7257e5f03e8 AS own-database


FROM own-sources AS own-binaries
ENV CARGO_PROFILE_RELEASE_LTO=off
COPY --from=own-dashboard /source/crates/features crates/features
COPY --from=own-dashboard /source/plugins plugins
COPY deploy/docker/build-own-plugins /usr/local/bin/
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,id=tanuki-own,target=/source/target,sharing=locked \
  --mount=type=bind,from=own-database,target=/postgres \
  distrust-cache && build-own-plugins


FROM $RELEASED_TANUKI AS own-tanuki
ARG RELEASE
LABEL org.opencontainers.image.version=$RELEASE
COPY --from=own-binaries /binaries/ /usr/local/bin/


FROM $RELEASED_WORKER AS own-worker
ARG RELEASE
LABEL org.opencontainers.image.version=$RELEASE
COPY --from=own-binaries /binaries/tanuki-worker /usr/local/bin/
