# The Pegboard server image (phase 4 design, "컨테이너와 자체 호스팅"). Built from this repository,
# never published:
#   docker build -f server/Dockerfile -t pegboard-server:local .
# No secret is in the image: the data (accounts, logs) lives in the /data volume.

# Base images pinned by digest (the multi-platform index): update both together, and
# the Rust version with rust-toolchain.toml.
FROM rust:1.99-bookworm@sha256:e6f2cff35d0f309acf8433b4f05878ed77092602c5065cc81801177da0bb3a9c AS build
WORKDIR /src
COPY . .
# One step that also drops the build tree and the crate downloads: a small server's disk
# keeps only the binary of this stage.
RUN cargo build --locked --release -p pegboard-server \
 && install -D -m 0755 target/release/pegboard-server /out/pegboard-server \
 && mkdir -p /out/data \
 && rm -rf target "$CARGO_HOME/registry" "$CARGO_HOME/git"

FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f
COPY --from=build /out/pegboard-server /usr/local/bin/pegboard-server
COPY --from=build --chown=nonroot:nonroot /out/data /data
ENV PEGBOARD_SERVER_DATA=/data
VOLUME /data
EXPOSE 8443
USER nonroot
ENTRYPOINT ["/usr/local/bin/pegboard-server"]
# Plain HTTP for a TLS proxy in front; PEGBOARD_PUBLIC_URL says the public address. Whoever
# runs a proxy adds --trust-proxy (compose.yaml does): believing X-Forwarded-For
# without one would let any client choose its address.
CMD ["serve", "--listen", "0.0.0.0:8443", "--plain-http"]
