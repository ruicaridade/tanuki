.PHONY: setup develop database dashboard build migrate prepare format lint test test-programs audit check

DASHBOARD := plugins/interfaces/dashboard/web
SERVER := postgres://tanuki:tanuki@127.0.0.1:5432

export TANUKI_TEST_DATABASE_URL ?= $(SERVER)/postgres

setup:
	npm ci --ignore-scripts --prefix $(DASHBOARD)
	prek install
	test -f .env || cp .env.example .env

develop:
	scripts/develop

database:
	docker compose up --detach --wait postgres
	DATABASE_URL=$(SERVER)/tanuki scripts/prepare-database

dashboard:
	npm run --prefix $(DASHBOARD) build

build: dashboard
	cargo build --release --locked --package tanuki-server --package tanuki-computer --package tanuki-kubernetes --package tanuki-docker --package tanuki-acp --package tanuki-plugin-host --package tanuki-linear

migrate:
	cargo run --release --locked --bin tanuki -- migrate

prepare:
	DATABASE_URL=$(SERVER)/tanuki scripts/prepare-database
	DATABASE_URL=$(SERVER)/tanuki cargo sqlx prepare --workspace -- --locked --all-targets --all-features

format:
	cargo fmt --all

lint:
	cargo clippy --workspace --all-targets --all-features --locked -- --deny warnings

test:
	cargo test --workspace --all-features --locked

test-programs:
	cargo test --package tanuki-claude-code --package tanuki-codex --locked -- --ignored

audit:
	cargo deny --locked check advisories licenses sources
	npm audit --prefix $(DASHBOARD) --audit-level=high --omit=dev

check: lint test
	npm run --prefix $(DASHBOARD) check
	prek run --all-files
