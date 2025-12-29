CARGO_SEARCH := $(wildcard $(HOME)/.cargo/bin/cargo /usr/bin/cargo /usr/local/bin/cargo)
CARGO ?= $(firstword $(CARGO_SEARCH) cargo)
API_HOST ?= 127.0.0.1
API_PORT ?= 3000
API_URL := http://$(API_HOST):$(API_PORT)

.PHONY: dev build build-all web-build test test-all test-core test-config test-web clean

# Run all tests (Rust and Web)
test: test-rust test-web

test-rust:
	$(CARGO) test --workspace

test-web:
	cd apps/mcp-director-web && npm test

# Build CLI (includes web UI build via build.rs)
build:
	$(CARGO) build -p mcp-director-cli --release

# Build full Rust workspace (includes CLI)
build-all:
	$(CARGO) build --workspace --release

# Build web UI assets only
web-build:
	cd apps/mcp-director-web && npm ci && npm run build

# Run CLI + Web UI in dev mode (HMR)
dev:
	@bash -c 'set -e; \
	WEB_DIR="apps/mcp-director-web"; \
	API_HOST="$(API_HOST)"; \
	API_PORT="$(API_PORT)"; \
	API_URL="$(API_URL)"; \
	if [ ! -f "$$WEB_DIR/build/index.html" ]; then \
	  echo "Web build missing; running npm install && npm run build..."; \
	  cd "$$WEB_DIR" && npm install && npm run build; \
	fi; \
	trap "kill 0" EXIT; \
	MCP_DIRECTOR_SKIP_WEB_BUILD=1 $(CARGO) run -p mcp-director-cli -- serve --no-web --no-stdio & \
	CLI_PID="$$!"; \
	for i in $$(seq 1 80); do \
	  if (echo > /dev/tcp/$$API_HOST/$$API_PORT) >/dev/null 2>&1; then \
	    break; \
	  fi; \
	  if ! kill -0 $$CLI_PID >/dev/null 2>&1; then \
	    echo "mcp-director exited before API became ready."; \
	    exit 1; \
	  fi; \
	  sleep 0.25; \
	done; \
	if ! (echo > /dev/tcp/$$API_HOST/$$API_PORT) >/dev/null 2>&1; then \
	  echo "API not ready on $$API_URL. Check config or port availability."; \
	  exit 1; \
	fi; \
	cd "$$WEB_DIR" && MCP_DIRECTOR_API_URL="$$API_URL" npm run dev & \
	wait'

# Same as test, kept for compatibility
test-all: test

# Tests for specific crates
test-core:
	$(CARGO) test -p mcp-director-core

test-config:
	$(CARGO) test -p mcp-director-config

test-cli:
	$(CARGO) test -p mcp-director-cli

# Coverage check (requires cargo-tarpaulin)
coverage:
	$(CARGO) tarpaulin --workspace --out Html

clean:
	$(CARGO) clean
