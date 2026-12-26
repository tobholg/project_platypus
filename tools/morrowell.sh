#!/bin/sh
# Launch the live title. Keep PLATYPUS_SAVE_DIR if the caller picked one.
#   tools/morrowell.sh test   silently, no window: a new world from the title is
#                             entered, three times over (saves of its own)
set -eu
cd "$(dirname "$0")/.."
unset PLATYPUS_SCENARIO PLATYPUS_OFFSCREEN PLATYPUS_HEADLESS PLATYPUS_FRESH PLATYPUS_SPAWN PLATYPUS_FILM
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_TITLE=1
game="${CARGO_TARGET_DIR:-target}/release/platypus"
if [ ! -x "$game" ]; then
    cargo build --release -p platypus --bin platypus
fi
if [ "${1:-}" = test ]; then
    logs=$(mktemp -d "${TMPDIR:-/tmp}/platypus-title.XXXXXX")
    for n in 1 2 3; do
        PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_SAVE_DIR="$logs/saves$n" PLATYPUS_SCENARIO=title PLATYPUS_SCENARIO_SECS=16 RUST_LOG=info \
            "$game" >"$logs/$n.log" 2>&1 &
    done
    wait
    for n in 1 2 3; do
        grep -q "journey: playing" "$logs/$n.log" || { echo "Never got into the world. Logs in $logs" >&2; exit 1; }
    done
    echo "Title to a new world, three times: well"
    exit
fi
exec "$game"
