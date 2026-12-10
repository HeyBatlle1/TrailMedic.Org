# tm-server container. Build from the REPOSITORY ROOT (the workspace):
#
#   docker build -f crates/tm-server/Dockerfile -t tm-server .
#
# On Railway: set RAILWAY_DOCKERFILE_PATH=crates/tm-server/Dockerfile and keep
# the build context at the repo root. Configuration is environment only; see
# crates/tm-server/.env.example.

# ---- build ----
FROM rust:1.89-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
# SQL migrations are compiled into the binary (sqlx::migrate!), so no extra files ship.
RUN cargo build --release --locked -p tm-server \
 && mkdir -p /out/packs \
 && cp target/release/tm-server /out/tm-server

# ---- run ----
# distroless/cc: glibc + libgcc only, no shell, no package manager. TLS is rustls.
FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /out/tm-server /usr/local/bin/tm-server
# Empty packs folder owned by the runtime user. Mount a volume here, or add a
# stage that copies the compiled packs (latest.json + <hash>.json) into it.
COPY --from=build --chown=65532:65532 /out/packs /srv/packs
ENV TM_PACKS_DIR=/srv/packs
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/tm-server"]
