# Build stage
FROM rust:1.82-slim as builder

# Install build dependencies including Node.js for frontend build
RUN apt-get update && apt-get install -y pkg-config libssl-dev curl && \
    curl -fsSL https://deb.nodesource.com/setup_20.x | bash - && \
    apt-get install -y nodejs && \
    rm -rf /var/lib/apt/lists/*

WORKDIR /usr/src/mcp-director
COPY . .

# Build the CLI
RUN cargo build --release -p mcp-director-cli

# Build the Web Interface
WORKDIR /usr/src/mcp-director/apps/mcp-director-web
RUN npm install && npm run build

# Runtime stage
FROM debian:bookworm-slim

WORKDIR /app

# Install runtime dependencies and Node.js for running the web interface
RUN apt-get update && apt-get install -y libssl3 ca-certificates curl && \
    curl -fsSL https://deb.nodesource.com/setup_20.x | bash - && \
    apt-get install -y nodejs && \
    rm -rf /var/lib/apt/lists/*

# Copy binary from builder
COPY --from=builder /usr/src/mcp-director/target/release/mcp-director /usr/local/bin/mcp-director

# Copy web interface from builder
COPY --from=builder /usr/src/mcp-director/apps/mcp-director-web /app/apps/mcp-director-web

# Copy default config
COPY config/default.yaml /app/config/default.yaml

# Create directory for SQLite database
RUN mkdir -p /app/data

EXPOSE 3000

ENTRYPOINT ["mcp-director"]
CMD ["serve", "--config", "/app/config/default.yaml"]
