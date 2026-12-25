# Doppio as a container image: `docker build -t doppio .`
#
#   web    Node builds the web app
#   build  Rust compiles a release binary against Debian 12's glibc
#   run    distroless cc (glibc, libgcc, CA certificates), as the user `nonroot` (65532)
#
# scripts/test-image.sh fails when these versions differ from .tool-versions.

ARG NODE_VERSION=26.8.1
ARG RUST_VERSION=1.100.1

FROM node:${NODE_VERSION}-bookworm-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json web/.npmrc ./
RUN npm ci --no-audit --no-fund
COPY LICENSE /src/
COPY licenses/*-OFL.txt /src/licenses/
COPY web ./
RUN npm run build

FROM rust:${RUST_VERSION}-bookworm AS build
ARG CARGO_BUILD_JOBS
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
# The commit, which `GET /status` reports as the version.
ARG DOPPIO_REVISION
RUN cargo build --release --locked -p doppio-server
RUN install -D target/release/doppio /out/usr/local/bin/doppio \
 && install -d -m 0700 /out/data

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /out/usr/local/bin/doppio /usr/local/bin/doppio
COPY --from=web /src/web/dist /usr/share/doppio/web
COPY --from=build --chown=65532:65532 /out/data /data
ENV DOPPIO_LISTEN=0.0.0.0:7380 \
    DOPPIO_DATA_DIR=/data \
    DOPPIO_WEB_DIR=/usr/share/doppio/web
USER 65532:65532
VOLUME /data
EXPOSE 7380
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
  CMD ["/usr/local/bin/doppio", "health"]
ENTRYPOINT ["/usr/local/bin/doppio"]
CMD ["serve"]
