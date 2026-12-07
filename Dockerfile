# The build image of the kit: the ACAP Native SDK plus Rust, for one architecture.
# "node tools/acap.mjs build" builds it once as "acapkit-build" (aarch64) or "acapkit-build-armv7hf"
# (ARCH=armv7hf) and then copies the sources into a container of it (to /src; no folder is shared).
ARG SDK_VERSION=12.11.0
ARG ARCH=aarch64
FROM axisecp/acap-native-sdk:${SDK_VERSION}-${ARCH}-ubuntu24.04

ENV RUSTUP_HOME=/opt/rust/rustup \
    CARGO_HOME=/opt/rust/cargo \
    PATH=/opt/rust/cargo/bin:${PATH}

# A native compiler for build scripts; the SDK image has only the cross one.
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev && rm -rf /var/lib/apt/lists/*

ARG RUST_VERSION=1.100.1
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain ${RUST_VERSION} -t aarch64-unknown-linux-gnu -t armv7-unknown-linux-gnueabihf

# Rust links with the SDK's cross compiler, which needs the SDK environment (sysroot, flags). The
# compiler line is read from that environment once, here: reading it at link time fails, because
# cargo sets LD_LIBRARY_PATH and the SDK script refuses to run with it.
RUN bash -c '. /opt/axis/acapsdk/environment-setup* >/dev/null && printf "#!/bin/bash\nexec %s \"\$@\"\n" "$CC" > /usr/local/bin/acap-cc' \
    && chmod +x /usr/local/bin/acap-cc && cat /usr/local/bin/acap-cc
ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=/usr/local/bin/acap-cc \
    CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER=/usr/local/bin/acap-cc

WORKDIR /src
