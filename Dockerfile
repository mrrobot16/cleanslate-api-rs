# Multi-stage Dockerfile for Fly.io deployment
FROM rust:1.85-slim-bookworm AS builder

WORKDIR /app

# Cache dependency builds
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs && cargo build --release && rm -rf src

# Build actual application
COPY src ./src
RUN touch src/main.rs && cargo build --release

FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -r -u 10001 appuser

COPY --from=builder /app/target/release/cleanslate-api-rs /usr/local/bin/cleanslate-api-rs

USER appuser
ENV PORT=8080
EXPOSE 8080

CMD ["/usr/local/bin/cleanslate-api-rs"]
