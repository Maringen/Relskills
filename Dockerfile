# syntax=docker/dockerfile:1

# ---------------------------------------------------------------------------
# Build stage
# ---------------------------------------------------------------------------
FROM rust:1-bookworm AS builder
WORKDIR /app

# The `relate` crate is pulled from git, so the builder needs git + CA certs.
RUN apt-get update \
    && apt-get install -y --no-install-recommends git ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# Compile dependencies against a placeholder main so the (slow) dependency
# build is cached across source-only changes.
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src \
    && echo 'fn main() {}' > src/main.rs \
    && cargo build --release \
    && rm -rf src

# Real sources and the Cytoscape frontend.
COPY src ./src
COPY static ./static
# Cargo judges freshness by mtime. Docker COPY keeps the sources' mtimes, which
# can be older than the placeholder build above, so cargo would consider the
# crate fresh and leave the empty `fn main() {}` binary in the image. Touch the
# sources to force a real rebuild of the app.
RUN touch src/*.rs && cargo build --release

# ---------------------------------------------------------------------------
# Runtime stage
# ---------------------------------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home app

WORKDIR /app

COPY --from=builder /app/target/release/relskills /usr/local/bin/relskills
COPY static ./static

# Persistent graph store lives on a volume so the demo data survives restarts.
RUN mkdir -p /data && chown -R app:app /data /app
VOLUME ["/data"]

USER app

ENV BIND_ADDR=0.0.0.0:5000 \
    STATIC_DIR=/app/static \
    RELATE_DATABASE=/data/relskills.rl \
    RELSKILLS_SEED=1

EXPOSE 5000

ENTRYPOINT ["/usr/local/bin/relskills"]
