FROM rust:1.100.1-alpine@sha256:18f976945a72e7862f00f6aa3b3c96e4abb0db4316dbb098498b0eb1b936c915 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY deploy/selinux/netguard_guard.cil deploy/selinux/netguard_guard.cil
COPY deploy/apparmor/profiles deploy/apparmor/profiles
RUN RUSTFLAGS="-C target-feature=+crt-static" cargo build --locked --release

FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
RUN apt-get update \
    && apt-get install --no-install-recommends -y nftables \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/netguard /usr/local/bin/netguard
ENTRYPOINT ["/usr/local/bin/netguard"]
