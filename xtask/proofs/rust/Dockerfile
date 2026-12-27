FROM docker.io/library/rust:1.99.1-trixie@sha256:8a4e90c7946b74626488b1446f712c0fe0ed1a596cbd3d871684bc9c5433ae07 AS worker

ENV CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
WORKDIR /source
COPY Cargo.toml Cargo.toml
COPY Cargo.lock Cargo.lock
COPY .cargo/config.toml .cargo/config.toml
COPY xtask/ xtask/
COPY crates/sivi-core/ crates/sivi-core/
COPY crates/sivi-theme/ crates/sivi-theme/
COPY crates/sivi-markdown/ crates/sivi-markdown/
COPY crates/sivi-typst/Cargo.toml crates/sivi-typst/Cargo.toml
COPY crates/sivi-typst/src/lib.rs crates/sivi-typst/src/lib.rs
COPY crates/sivi/Cargo.toml crates/sivi/Cargo.toml
COPY crates/sivi/src/lib.rs crates/sivi/src/lib.rs
COPY crates/sivi/src/main.rs crates/sivi/src/main.rs
COPY fuzz/ fuzz/
COPY themes/ themes/
COPY fonts/catalog.toml fonts/catalog.toml
COPY verification/tools.toml verification/tools.toml
RUN --mount=type=cache,id=sivi-worker-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=sivi-worker-target,target=/source/target,sharing=locked \
    cargo build --locked --package xtask \
    && cp target/debug/xtask /usr/local/bin/sivi-proof-worker \
    && for manifest in Cargo.toml fuzz/Cargo.toml xtask/proofs/*/Cargo.toml; do \
        cargo fetch --locked --manifest-path "$manifest" || exit 1; \
    done \
    && mkdir -p /opt/sivi \
    && cp -a /usr/local/cargo/registry /opt/sivi/registry
RUN --network=none for manifest in Cargo.toml fuzz/Cargo.toml xtask/proofs/*/Cargo.toml; do \
        CARGO_HOME=/opt/sivi cargo metadata --frozen --format-version 1 --manifest-path "$manifest" >/dev/null || exit 1; \
    done

FROM worker AS boundary

ENV CARGO_NET_OFFLINE=true CARGO_TARGET_DIR=/out/build TMPDIR=/out/tmp
RUN mkdir -p /out/tmp

FROM docker.io/library/rust:1.99.1-trixie@sha256:8a4e90c7946b74626488b1446f712c0fe0ed1a596cbd3d871684bc9c5433ae07 AS tools

ENV CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
WORKDIR /source
RUN mkdir -p /out/tmp

FROM tools AS kani
ARG KANI_VERSION
RUN cargo install --locked kani-verifier --version ${KANI_VERSION} \
    && cargo kani setup
COPY --from=worker /opt/sivi/registry /usr/local/cargo/registry
COPY --from=worker /usr/local/bin/sivi-proof-worker /usr/local/bin/sivi-proof-worker
ENV CARGO_NET_OFFLINE=true CARGO_TARGET_DIR=/out/build TMPDIR=/out/tmp

FROM tools AS nightly
ARG NIGHTLY
RUN rustup toolchain install ${NIGHTLY} --profile minimal --component rust-src

FROM nightly AS miri
RUN rustup component add --toolchain ${NIGHTLY} miri \
    && cargo +${NIGHTLY} miri setup
ARG NEXTEST_VERSION
ARG NEXTEST_SHA256
ADD --checksum=sha256:${NEXTEST_SHA256} https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-${NEXTEST_VERSION}/cargo-nextest-${NEXTEST_VERSION}-x86_64-unknown-linux-gnu.tar.gz /tmp/nextest.tar.gz
RUN tar -xzf /tmp/nextest.tar.gz -C /usr/local/cargo/bin \
    && cargo nextest --version \
    && rm /tmp/nextest.tar.gz
COPY --from=worker /opt/sivi/registry /usr/local/cargo/registry
COPY --from=worker /usr/local/bin/sivi-proof-worker /usr/local/bin/sivi-proof-worker
ENV CARGO_NET_OFFLINE=true CARGO_TARGET_DIR=/out/build TMPDIR=/out/tmp

FROM nightly AS fuzz
ARG FUZZ_VERSION
ARG FUZZ_SHA256
ADD --checksum=sha256:${FUZZ_SHA256} https://github.com/rust-fuzz/cargo-fuzz/releases/download/${FUZZ_VERSION}/cargo-fuzz-${FUZZ_VERSION}-x86_64-unknown-linux-musl.tar.gz /tmp/fuzz.tar.gz
RUN tar -xzf /tmp/fuzz.tar.gz -C /usr/local/cargo/bin \
    && cargo fuzz --version \
    && rm /tmp/fuzz.tar.gz
COPY --from=worker /opt/sivi/registry /usr/local/cargo/registry
COPY --from=worker /usr/local/bin/sivi-proof-worker /usr/local/bin/sivi-proof-worker
ENV CARGO_NET_OFFLINE=true CARGO_TARGET_DIR=/out/build TMPDIR=/out/tmp

FROM tools AS mutants
ARG MUTANTS_VERSION
ARG MUTANTS_SHA256
ADD --checksum=sha256:${MUTANTS_SHA256} https://github.com/sourcefrog/cargo-mutants/releases/download/v${MUTANTS_VERSION}/cargo-mutants-x86_64-unknown-linux-gnu.tar.gz /tmp/mutants.tar.gz
RUN tar -xzf /tmp/mutants.tar.gz -C /usr/local/cargo/bin \
    && cargo mutants --version \
    && rm /tmp/mutants.tar.gz
COPY --from=worker /opt/sivi/registry /usr/local/cargo/registry
COPY --from=worker /usr/local/bin/sivi-proof-worker /usr/local/bin/sivi-proof-worker
ENV CARGO_NET_OFFLINE=true CARGO_TARGET_DIR=/out/build TMPDIR=/out/tmp

FROM tools AS verus
ARG VERUS_TOOLCHAIN
RUN rustup toolchain install ${VERUS_TOOLCHAIN} --profile minimal --component rustc-dev --component llvm-tools
ARG VERUS_VERSION
ARG VERUS_SHA256
ADD --checksum=sha256:${VERUS_SHA256} https://github.com/verus-lang/verus/releases/download/release/${VERUS_VERSION}/verus-${VERUS_VERSION}-x86-linux.zip /tmp/verus.zip
ARG Z3_VERSION
ARG Z3_SHA256
ADD --checksum=sha256:${Z3_SHA256} https://github.com/Z3Prover/z3/releases/download/z3-${Z3_VERSION}/z3-${Z3_VERSION}-x64-glibc-2.39.zip /tmp/z3.zip
RUN apt-get update && apt-get install --no-install-recommends -y unzip=6.0-29+deb13u1 \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /opt/sivi/verus \
    && unzip -q /tmp/verus.zip -d /opt/sivi/verus \
    && unzip -q /tmp/z3.zip -d /opt \
    && ln -s /opt/z3-${Z3_VERSION}-x64-glibc-2.39/bin/z3 /usr/local/bin/z3 \
    && rm /tmp/verus.zip /tmp/z3.zip
COPY --from=worker /opt/sivi/registry /usr/local/cargo/registry
COPY --from=worker /usr/local/bin/sivi-proof-worker /usr/local/bin/sivi-proof-worker
ENV CARGO_NET_OFFLINE=true CARGO_TARGET_DIR=/out/build TMPDIR=/out/tmp
