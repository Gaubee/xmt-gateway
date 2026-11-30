# syntax=docker/dockerfile:1

# ---------- build stage ----------
FROM rust:1-slim-bookworm AS builder
WORKDIR /build

# Build real sources. We intentionally avoid the "dummy main.rs" trick: it
# produced an empty fn main(){} binary that got cached and shipped to users.
# CACHEBUST is passed from CI (commit sha) so this layer can never reuse a
# stale binary from the GHA cache.
ARG CACHEBUST=local
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release

# ---------- runtime stage ----------
FROM debian:bookworm-slim
WORKDIR /app
RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates tzdata && \
    rm -rf /var/lib/apt/lists/*
ENV TZ=Asia/Shanghai

COPY --from=builder /build/target/release/xmt-gateway /app/xmt-gateway
# Pre-built frontend (xmt-web `npm run build`) is copied straight from context.
COPY dist /app/dist
# config.toml is provided via bind mount at runtime (never baked into the image).

EXPOSE 3000
CMD ["/app/xmt-gateway"]
