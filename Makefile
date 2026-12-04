.PHONY: setup build images controller bot migrate migration lint format typecheck check

setup:
	uv sync
	uv run prek install
	test -f .env || cp .env.example .env

build:
	uv build

images:
	docker build --target controller -t tanuki-controller .
	docker build --target bot -t tanuki-bot .

controller:
	uv run tanuki-controller

bot:
	uv run tanuki-bot

migrate:
	uv run alembic --name controller upgrade head
	uv run alembic --name bot upgrade head

migration:
	@test -n "$(name)" -a -n "$(message)" || (echo 'usage: make migration name=<controller|bot> message="<change>"' && exit 1)
	uv run alembic --name $(name) revision --autogenerate -m "$(message)"

lint:
	uv run ruff check .

format:
	uv run ruff check --fix .
	uv run ruff format .

typecheck:
	uv run ty check

check:
	uv run prek run --all-files
	scripts/check-migrations
