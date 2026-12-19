.PHONY: setup db dashboard build migrate migration lint format typecheck check

DASHBOARD := packages/core/tanuki/plugins/interfaces/dashboard/web

setup:
	uv sync --all-packages --all-extras
	npm ci --prefix $(DASHBOARD)
	uv run prek install
	test -f .env || cp .env.example .env

db:
	docker compose up --detach --wait postgres

dashboard:
	npm run --prefix $(DASHBOARD) build

build: dashboard
	uv build --all-packages

migrate:
	uv run --package tanuki tanuki-migrate

migration:
	uv run --package tanuki alembic -c packages/core/tanuki/alembic.ini revision --autogenerate -m "$(message)"

lint:
	uv run ruff check .

format:
	uv run ruff check --fix .
	uv run ruff format .

typecheck:
	uv run ty check

check:
	npm run --prefix $(DASHBOARD) check
	uv run prek run --all-files
	scripts/check-migrations --workflows
