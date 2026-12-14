# The Linux build environment (#129): Ubuntu 24.04 with the workspace's
# pinned toolchain and tools, and nothing else. No source and no build output
# live in the image: run.sh mounts the checkout, and keeps the cargo cache and
# the target dir in named volumes. Build it with build-image.sh, which passes
# pins.env.
ARG BASE_IMAGE=ubuntu:24.04
FROM ${BASE_IMAGE}

ARG TARGETARCH
ARG APT_SNAPSHOT
ARG RUSTUP_VERSION
ARG RUSTUP_SHA256_AMD64
ARG RUSTUP_SHA256_ARM64
ARG MISE_VERSION
ARG MISE_SHA256_AMD64
ARG MISE_SHA256_ARM64

# The Linux job's packages (.github/workflows/linux.yml), plus what that
# runner image has already: a C toolchain, git, curl, and file for
# `just verify-artifacts`.
# The archive as of APT_SNAPSHOT (snapshot.ubuntu.com), so the system
# libraries don't change under a rebuild. The snapshot service is https-only
# and the base image has no CA certificates: those alone come from the live
# archive first (apt checks them against the Ubuntu archive key all the same).
RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ca-certificates \
    && apt-get update --snapshot "${APT_SNAPSHOT}" \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends --snapshot "${APT_SNAPSHOT}" \
        curl file g++ gcc git make xz-utils \
        libdbus-1-dev libexpat1-dev libfontconfig-dev libfreetype-dev libinput-dev \
        libseat-dev libudev-dev libwayland-dev libxkbcommon-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*

# Everything below belongs to an unprivileged user; containers run as it.
ENV RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    CARGO_TARGET_DIR=/opt/target \
    MISE_DATA_DIR=/opt/mise \
    PATH=/opt/cargo/bin:/opt/tools/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
# The base image's uid 1000 is "ubuntu"; ours is "builder".
RUN userdel --remove ubuntu && useradd --uid 1000 --create-home builder \
    && mkdir -p /opt/rustup /opt/cargo/registry /opt/cargo/git /opt/target /opt/mise /opt/tools/bin /opt/pins \
    && chown -R 1000:1000 /opt

# Download a pinned file and check it, per architecture.
RUN printf '%s\n' '#!/bin/sh' 'set -eu' \
        'curl --proto =https --tlsv1.2 -fsSL "$1" -o "$3"' \
        'echo "$2  $3" | sha256sum -c -' > /usr/local/bin/fetch-pinned \
    && chmod +x /usr/local/bin/fetch-pinned \
    && case "${TARGETARCH}" in \
        amd64) rust=x86_64; mise=x64; rustup_sha="${RUSTUP_SHA256_AMD64}"; mise_sha="${MISE_SHA256_AMD64}" ;; \
        arm64) rust=aarch64; mise=arm64; rustup_sha="${RUSTUP_SHA256_ARM64}"; mise_sha="${MISE_SHA256_ARM64}" ;; \
        *) echo "unsupported architecture ${TARGETARCH}" >&2; exit 1 ;; \
    esac \
    && fetch-pinned "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/${rust}-unknown-linux-gnu/rustup-init" \
        "${rustup_sha}" /tmp/rustup-init \
    && fetch-pinned "https://github.com/jdx/mise/releases/download/v${MISE_VERSION}/mise-v${MISE_VERSION}-linux-${mise}" \
        "${mise_sha}" /usr/local/bin/mise \
    && chmod 755 /tmp/rustup-init /usr/local/bin/mise

USER builder
WORKDIR /opt/pins

# rustup with no toolchain, then exactly the one rust-toolchain.toml names.
COPY --chown=builder rust-toolchain.toml ./
RUN /tmp/rustup-init -y --no-modify-path --profile minimal --default-toolchain none \
    && rustup toolchain install \
    && rustc --version

# Tools from mise.lock (checksummed), linked onto PATH so the container
# needs no mise activation and never reads the checkout's mise config.
# Following links (-L): some tools' bin path is mise's .mise-bins, links to
# the binaries in the release's own folder (uv, ruff).
COPY --chown=builder mise.toml mise.lock ./
RUN mise trust /opt/pins/mise.toml \
    && mise install --locked \
    && for dir in $(mise bin-paths); do \
        find -L "${dir}" -maxdepth 1 -type f -perm -u+x -exec ln -s {} /opt/tools/bin/ \; ; \
    done \
    && just --version && jq --version && cargo-deny --version && uv --version && ruff --version

WORKDIR /src
