.DEFAULT_GOAL := help

COV_MIN ?= 90

.PHONY: help check test lint coverage run migrate worker new-service hooks secrets up down smoke

help: ## List targets
	@awk 'BEGIN {FS = ":.*## "} /^[a-zA-Z0-9_-]+:.*## / {printf "%-16s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

check: lint test smoke ## Every gate a commit has to pass

test: ## Unit and boundary tests
	cargo test --workspace

lint: ## Format check and clippy
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings

coverage: ## Branch coverage gate on the inner layers (rule 15)
	@if ! cargo llvm-cov --version >/dev/null 2>&1; then echo "cargo llvm-cov is missing: cargo install cargo-llvm-cov"; exit 1; fi
	cargo llvm-cov --workspace --branch \
		--ignore-filename-regex "/crates/(api|infrastructure)/src|/src/(main|bin)/" \
		--fail-under-lines $(COV_MIN)

run: ## Start the example service on port 8080
	cargo run -p svc-template

smoke: ## Boot the binary and drive both doors over a socket (builds first)
	bash scripts/smoke.sh

migrate: ## Apply the platform DDL, then the service tables
	cargo run -p svc-template -- migrate

worker: ## Run the outbox relay against the broker
	cargo run -p svc-template --bin svc-template-worker

new-service: ## Copy the skeleton: make new-service NAME=billing
	python scripts/new_service.py $(NAME)

hooks: ## Install git hooks: gitleaks, cargo test, commit message
	@command -v pre-commit >/dev/null 2>&1 || uv tool install pre-commit
	@command -v pre-commit >/dev/null 2>&1 \
		&& pre-commit install --install-hooks \
		|| "$$HOME/.local/bin/pre-commit" install --install-hooks

secrets: ## Secret scan over the whole tree, same rules as the hook
	@command -v pre-commit >/dev/null 2>&1 \
		&& pre-commit run gitleaks --all-files \
		|| "$$HOME/.local/bin/pre-commit" run gitleaks --all-files

up: ## Start Postgres, the API and the gateway
	docker compose -f deploy/compose/compose.yml up --build

down: ## Stop the local stack
	docker compose -f deploy/compose/compose.yml down -v
