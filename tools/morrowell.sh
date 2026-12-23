#!/bin/sh
# Launch the live title. Keep PLATYPUS_SAVE_DIR if the caller picked one.
set -eu
cd "$(dirname "$0")/.."
unset PLATYPUS_SCENARIO PLATYPUS_OFFSCREEN PLATYPUS_HEADLESS PLATYPUS_FRESH PLATYPUS_SPAWN PLATYPUS_FILM
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_TITLE=1
game="${CARGO_TARGET_DIR:-target}/release/platypus"
if [ ! -x "$game" ]; then
    cargo build --release -p platypus --bin platypus
fi
exec "$game"
