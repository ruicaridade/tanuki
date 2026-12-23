.PHONY: setup database dashboard build migrate prepare format lint test check

DASHBOARD := plugins/interfaces/dashboard/web
SERVER := postgres://tanuki:tanuki@127.0.0.1:5432

export TANUKI_TEST_DATABASE_URL ?= $(SERVER)/postgres

setup:
	npm ci --prefix $(DASHBOARD)
	prek install
	test -f .env || cp .env.example .env

database:
	docker compose up --detach --wait postgres
	DATABASE_URL=$(SERVER)/tanuki scripts/prepare-database

dashboard:
	npm run --prefix $(DASHBOARD) build

build: dashboard
	cargo build --release

migrate:
	cargo run --release --bin tanuki -- migrate

prepare:
	DATABASE_URL=$(SERVER)/tanuki scripts/prepare-database
	DATABASE_URL=$(SERVER)/tanuki cargo sqlx prepare --workspace -- --all-targets --all-features

format:
	cargo fmt --all

lint:
	cargo clippy --workspace --all-targets --all-features -- --deny warnings

test:
	cargo test --workspace --all-features

check: lint test
	npm run --prefix $(DASHBOARD) check
	prek run --all-files
