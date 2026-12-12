.PHONY: setup db dashboard build images push run infra migrate migration lint format typecheck check

DASHBOARD := tanuki/plugins/dashboard/web
TAG ?= $(shell git rev-parse --short HEAD)

setup:
	uv sync --all-extras
	npm ci --prefix infra
	npm ci --prefix $(DASHBOARD)
	uv run prek install
	test -f .env || cp .env.example .env

db:
	docker compose up --detach --wait postgres

dashboard:
	npm run --prefix $(DASHBOARD) build

build: dashboard
	uv build
	npm run --prefix infra build

images:
	docker build -t tanuki .

push:
	repository=$$(aws cloudformation describe-stacks --stack-name Tanuki --query "Stacks[0].Outputs[?OutputKey=='RepositoryUri'].OutputValue" --output text) && \
	(docker buildx inspect tanuki > /dev/null 2>&1 || docker buildx create --name tanuki --driver docker-container) && \
	aws ecr get-login-password | docker login --username AWS --password-stdin "$${repository%%/*}" && \
	docker buildx build --builder tanuki --platform linux/amd64,linux/arm64 --tag "$$repository:$(TAG)" --push .

run: dashboard
	uv run tanuki

infra:
	npm run --prefix infra cdk -- synth --quiet $(if $(CLUSTER),--context clusterName=$(CLUSTER))
	aws cloudformation deploy --stack-name Tanuki --template-file infra/cdk.out/Tanuki.template.json --capabilities CAPABILITY_IAM
	aws cloudformation describe-stacks --stack-name Tanuki --query 'Stacks[0].Outputs' --output table

migrate:
	uv run alembic upgrade head

migration:
	@test -n "$(message)" || (echo 'usage: make migration message="<change>"' && exit 1)
	uv run alembic revision --autogenerate -m "$(message)"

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
