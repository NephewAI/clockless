# Runs inside the Kani FHS environment: installs Kani into its own cache once, then proves.
cache="$HOME/.cache/instruction-counter/kani"
export RUSTUP_HOME="$cache/rustup" CARGO_HOME="$cache/cargo" CARGO_TARGET_DIR=target/kani
export PATH="$CARGO_HOME/bin:$PATH"
if ! cargo kani --version 2>/dev/null | grep -q "$KANI_VERSION"; then
  rustup toolchain install stable --profile minimal
  cargo +stable install --locked kani-verifier --version "$KANI_VERSION"
  cargo kani setup
fi
cargo kani -p instruction-counter-core --tests
