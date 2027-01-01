# Quartermaster, the `qm` command, built in one stage and run from a small image in the next.
# The binary needs no database at build time: the migrations are embedded from
# ./migrations-sqlite and there are no compile-time checked queries (SQLX_OFFLINE is set so
# that stays true). The build compiles the C source of SQLite that a dependency carries.
# Base images are pinned by digest; Dependabot proposes the moves.
FROM rust:1.100-slim-bookworm@sha256:47145dcd375f5f2a29b245a79009b5a341c6001cf42e9bff5f5e5ab9f4abf16a AS builder
WORKDIR /build
ENV SQLX_OFFLINE=true
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations-sqlite ./migrations-sqlite
RUN cargo build --release --locked --bin qm

FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 10001 --create-home --shell /usr/sbin/nologin qm
COPY --from=builder /build/target/release/qm /usr/local/bin/qm
USER qm
WORKDIR /work
ENTRYPOINT ["qm"]
CMD ["--help"]
