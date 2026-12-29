# Helvyx server image. How to use it: docs/exploitation/DOCKER.md

FROM rust:1-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock VERSION ./
COPY crates crates
RUN cargo build --release --locked -p helvyx-cli

# poppler-utils: pdftotext reads the PDF files for the search (ADR-025).
FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl poppler-utils tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --user-group --home-dir /data --shell /usr/sbin/nologin helvyx \
    && install -d -o helvyx -g helvyx -m 750 /data
COPY --from=build /src/target/release/helvyx /usr/local/bin/helvyx
# config.toml, imported files and source passwords. A new named volume takes the owner of /data.
ENV HELVYX_CONFIG=/data/config.toml \
    HELVYX_DATA_DIR=/data \
    HELVYX_BIND=0.0.0.0 \
    HELVYX_PORT=8787 \
    RUST_LOG=helvyx=info,tower_http=warn
USER helvyx
WORKDIR /data
VOLUME /data
EXPOSE 8787
# 503 when the database does not answer.
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
    CMD ["curl", "-fsS", "-o", "/dev/null", "http://127.0.0.1:8787/healthz"]
CMD ["helvyx", "serve"]
