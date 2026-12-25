#!/bin/sh
# Compare the three cloaks, or wear one in a fresh world with normal controls.
set -eu
cd "$(dirname "$0")/.."
game="${CARGO_TARGET_DIR:-target}/release/platypus"
if [ ! -x "$game" ]; then
    cargo build --release -p platypus --bin platypus
fi
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE=off PLATYPUS_MODE=play PLATYPUS_TITLE=0
export PLATYPUS_VSYNC=1 PLATYPUS_SCENARIO_SECS="${PLATYPUS_SCENARIO_SECS:-3600}"
case "${1:-lineup}" in
    lineup)
        export PLATYPUS_SCENARIO=outfits PLATYPUS_WORLD=arena PLATYPUS_ARENA=flat
        export PLATYPUS_OUTFITS=cape,starter+captain_mantle,starter+dread_cloak,iron+captain_mantle,iron+dread_cloak
        export PLATYPUS_ZOOM="${PLATYPUS_ZOOM:-4}"
        exec "$game" ;;
    traveler) cape=travelers_cape ;;
    captain) cape=captain_mantle ;;
    dread) cape=dread_cloak ;;
    *) echo "Usage: $0 [lineup|traveler|captain|dread] [starter|leather|iron|...]" >&2; exit 2 ;;
esac
export PLATYPUS_SCENARIO=idle PLATYPUS_WORLD=small PLATYPUS_SEED=173
export PLATYPUS_ZOOM="${PLATYPUS_ZOOM:-3}" PLATYPUS_OUTFIT="${2:-starter}+$cape"
exec "$game"
