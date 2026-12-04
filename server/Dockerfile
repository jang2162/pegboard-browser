# The Pegboard server image (design 6.12). Built from this repository, never published:
#   docker build -f server/Dockerfile -t pegboard-server:local .
# No secret is in the image: the data (accounts, logs) lives in the /data volume.

FROM rust:1.99-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p pegboard-server \
 && install -D -m 0755 target/release/pegboard-server /out/pegboard-server \
 && mkdir -p /out/data

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /out/pegboard-server /usr/local/bin/pegboard-server
COPY --from=build --chown=nonroot:nonroot /out/data /data
ENV PEGBOARD_SERVER_DATA=/data
VOLUME /data
EXPOSE 8443
USER nonroot
ENTRYPOINT ["/usr/local/bin/pegboard-server"]
# Behind the TLS proxy of compose.example.yaml; PEGBOARD_PUBLIC_URL says the public address.
CMD ["serve", "--listen", "0.0.0.0:8443", "--plain-http", "--trust-proxy"]
