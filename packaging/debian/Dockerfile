FROM rust:1-trixie
RUN dpkg --add-architecture arm64 && apt-get update && apt-get install -y --no-install-recommends \
    cmake desktop-file-utils dpkg-dev g++-aarch64-linux-gnu just pkg-config \
    libgtk-4-dev libadwaita-1-dev libgstreamer1.0-dev \
    libgtk-4-dev:arm64 libadwaita-1-dev:arm64 libgstreamer1.0-dev:arm64 \
    && rustup target add aarch64-unknown-linux-gnu \
    && rm -rf /var/lib/apt/lists/*
