# --- build stage ---
FROM rust:1-bookworm AS builder
WORKDIR /build

COPY Cargo.toml Cargo.lock ./
COPY crates/common ./crates/common
COPY crates/probe ./crates/probe
COPY crates/server ./crates/server
COPY crates/tui ./crates/tui

RUN cargo build --release -p shawk-server

# --- runtime stage ---
FROM debian:bookworm-slim
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /build/target/release/shawk-server /app/shawk-server
COPY crates/server/migrations /app/migrations

EXPOSE 8080
ENTRYPOINT ["/app/shawk-server"]
