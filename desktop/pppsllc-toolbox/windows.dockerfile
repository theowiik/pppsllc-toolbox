FROM rust:1.99.1-trixie
RUN apt-get update && apt-get install -y --no-install-recommends nsis lld llvm clang \
    && rm -rf /var/lib/apt/lists/*
RUN rustup target add x86_64-pc-windows-msvc
RUN curl -L --proto '=https' --tlsv1.2 -sSf https://raw.githubusercontent.com/cargo-bins/cargo-binstall/main/install-from-binstall-release.sh | bash
RUN cargo binstall -y tauri-cli@2.12.4 cargo-xwin
ENV CARGO_TARGET_DIR=/target
WORKDIR /toolbox
CMD cargo tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis \
    && cp /target/x86_64-pc-windows-msvc/release/bundle/nsis/*.exe /out/
