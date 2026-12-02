# Quartermaster, the `qm` command, built in one stage and run from a small image in the next.
# The binary needs no database at build time: the migrations are embedded from
# ./migrations-sqlite and there are no compile-time checked queries (SQLX_OFFLINE is set so
# that stays true). The build compiles the C source of SQLite that a dependency carries.
# Base images are pinned by digest; Dependabot proposes the moves.
FROM rust:1.100-slim-bookworm@sha256:7c7d4eb4d05b7781187a327809466cfddf29753f6defdc3d19a0e291951b7a37 AS builder
WORKDIR /build
ENV SQLX_OFFLINE=true
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations-sqlite ./migrations-sqlite
RUN cargo build --release --locked --bin qm

FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 10001 --create-home --shell /usr/sbin/nologin qm
COPY --from=builder /build/target/release/qm /usr/local/bin/qm
USER qm
WORKDIR /work
ENTRYPOINT ["qm"]
CMD ["--help"]
