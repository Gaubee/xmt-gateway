# syntax=docker/dockerfile:1

# ---------- build stage ----------
FROM rust:1-slim-bookworm AS builder
WORKDIR /build

# Cache dependencies: copy manifests first, build a dummy to warm the cache.
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src && \
    echo 'fn main() {}' > src/main.rs && \
    cargo build --release && \
    rm -rf src target/release/xmt-gateway

# Copy real sources and rebuild (incremental, deps cached).
COPY src ./src
COPY dist ./dist
RUN cargo build --release

# ---------- runtime stage ----------
FROM debian:bookworm-slim
WORKDIR /app
RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates tzdata && \
    rm -rf /var/lib/apt/lists/*
ENV TZ=Asia/Shanghai

COPY --from=builder /build/target/release/xmt-gateway /app/xmt-gateway
COPY --from=builder /build/dist /app/dist
# config.toml is provided via bind mount at runtime (never baked into the image).

EXPOSE 3000
CMD ["/app/xmt-gateway"]
