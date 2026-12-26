FROM ubuntu:24.04@sha256:261d8cb462e9e7dba34577fd5e443220b1d9cc650157958bbab4523a5c5124e2

ARG RUST_VERSION=1.100.0
ARG RUSTUP_PACKAGE_VERSION=1.26.0-5ubuntu0.1

ENV DEBIAN_FRONTEND=noninteractive \
    CARGO_HOME=/opt/cargo \
    CARGO_TARGET_DIR=/opt/obdium-target \
    CARGO_TERM_COLOR=never \
    RUSTUP_HOME=/opt/rustup \
    PATH=/opt/cargo/bin:${PATH}

RUN apt-get update \
    && apt-get install --yes --no-install-recommends \
        bash \
        build-essential \
        ca-certificates \
        clang \
        coreutils \
        git \
        jq \
        libayatana-appindicator3-dev \
        libfontconfig1-dev \
        libgtk-3-dev \
        libudev-dev \
        libwayland-dev \
        libwebkit2gtk-4.1-dev \
        libx11-dev \
        libx11-xcb-dev \
        libxcursor-dev \
        libxdo-dev \
        libxkbcommon-dev \
        libxkbcommon-x11-dev \
        librsvg2-dev \
        libssl-dev \
        libxcb1-dev \
        make \
        patchelf \
        pkg-config \
        python3 \
        rsync \
        rustup=${RUSTUP_PACKAGE_VERSION} \
        tar \
        xauth \
        xinput \
        xvfb \
    && rm -rf /var/lib/apt/lists/*

RUN install -d "${CARGO_HOME}/bin" \
    && install -m 0755 /usr/bin/rustup "${CARGO_HOME}/bin/rustup" \
    && "${CARGO_HOME}/bin/rustup" set auto-self-update disable \
    && "${CARGO_HOME}/bin/rustup" toolchain install "${RUST_VERSION}" \
        --profile minimal \
        --component clippy \
        --component rustfmt \
    && "${CARGO_HOME}/bin/rustup" default "${RUST_VERSION}" \
    && for tool in cargo rustc clippy-driver rustfmt rustdoc; do \
        ln -sf rustup "${CARGO_HOME}/bin/${tool}"; \
    done \
    && rustc --version \
    && cargo --version

RUN useradd --uid 10001 --create-home --shell /usr/sbin/nologin obdium \
    && install -d -o obdium -g obdium /workspace /opt/cargo/registry /opt/cargo/git /opt/obdium-target \
    && chown -R obdium:obdium /opt/cargo /opt/rustup

COPY scripts/docker/validate-linux.sh /usr/local/bin/obdium-validate-linux
# Windows checkouts can give the interpreter line a trailing carriage return.
RUN sed -i 's/\r$//' /usr/local/bin/obdium-validate-linux && chmod 0755 /usr/local/bin/obdium-validate-linux

# The shared Cargo.lock gate runs "python" on Windows and Linux.
# Provide the same interpreter name only inside this validation image.
RUN ln -s /usr/bin/python3 /usr/local/bin/python

USER obdium
WORKDIR /workspace
RUN python -I -B -c "import tomllib"
# Exercise the installed executable as the runtime user before accepting the image.
RUN status=0; output="$(/usr/local/bin/obdium-validate-linux invalid-mode 2>&1)" || status=$?; test "$status" -eq 2 && test "$output" = 'Usage: obdium-validate-linux fetch|validate'
ENTRYPOINT ["/usr/local/bin/obdium-validate-linux"]
CMD ["validate"]
