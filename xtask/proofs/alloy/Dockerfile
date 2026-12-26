# The offline host of the Alloy obligations, which `cargo xtask proofs` runs with `--network none`.
FROM docker.io/library/eclipse-temurin:27-jre@sha256:e75a6c838b4ae25e225bd1c3d9cec1e705a2f451ab766b14315b93882623267d

# The release publishes no checksum file, so this file pins the digest of the jar the release serves.
ARG ALLOY_VERSION=6.2.0
ARG ALLOY_SHA256=6b8c1cb5bc93bedfc7c61435c4e1ab6e688a242dc702a394628d9a9801edb78d
RUN mkdir -m 0755 /opt/alloy
ADD --checksum=sha256:${ALLOY_SHA256} https://github.com/AlloyTools/org.alloytools.alloy/releases/download/v${ALLOY_VERSION}/org.alloytools.alloy.dist.jar /opt/alloy/alloy.jar
RUN echo "${ALLOY_SHA256}  /opt/alloy/alloy.jar" | sha256sum -c - \
    && chmod 0444 /opt/alloy/alloy.jar
