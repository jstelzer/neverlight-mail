from ubuntu:resolute

run apt update && apt  install -y curl just git gcc g++ libxkbcommon-dev pkg-config libdbus-1-dev && mkdir /app

run curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
env CARGO_HOME=/opt/cargo
env CARGO_TARGET_DIR=/opt/target
env RUSTUP_HOME=/opt/rustup
env PATH="/opt/cargo/bin:${PATH}"
env PATH="/root/.cargo/bin:${PATH}"
workdir /app
copy . .
# Warm up the cargo cache
run just dist-linux v0.3.0
