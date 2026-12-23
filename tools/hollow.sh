#!/bin/sh
# Build once with cargo build --release -p platypus --bin platypus
# tools/hollow.sh         playable cave, one hour, no saves
# tools/hollow.sh test    scripted lure and attack check, no window
set -eu
cd "$(dirname "$0")/.."
game="${CARGO_TARGET_DIR:-target}/release/platypus"
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE=off PLATYPUS_MODE=dev
export PLATYPUS_WORLD=arena PLATYPUS_ARENA=cave PLATYPUS_ZOOM=4
unset PLATYPUS_SPAWN
case "${1:-play}" in
  play)
    export PLATYPUS_SCENARIO=hollow PLATYPUS_VSYNC=1
    exec "$game" ;;
  test)
    # The starter kit has no steel hearts to absorb a blow before HP drops.
    export PLATYPUS_MODE=play
    export PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_HOUR=12
    export PLATYPUS_SCENARIO=hollow_test PLATYPUS_SCENARIO_SECS=17
    log=$(mktemp "${TMPDIR:-/tmp}/platypus-hollow.XXXXXXXX")
    echo "Hollow test log in $log"
    "$game" >"$log" 2>&1 ;;
  *) echo "Usage: $0 [play|test]" >&2; exit 2 ;;
esac
# Check the order, the remembered coordinates relative to the player,
# and actual HP. A charge into a lip of stone must not count as a hit.
awk '
/hollow: t / {
    sub(/^.*hollow: t /,"")
    gsub(/Vec2\(|,|\)/,"")
    print
    if (!start) start=$10
    if ($2=="leap") {
        n++
        if (n==1 && $7>140) pick=1
        if (n==2 && $7>40 && $7<120) lure=1
        if (n==3 && $7>=-1 && $7<=1) attack=1
    }
    if ($2=="recover" && n==1 && $4>130) crossed=1
    if (n<3 && $10<start) early=1
    if (n>=3 && $10<start) hurt=1
}
END {
    if (!pick || !crossed || !lure || !attack || early || !hurt) exit 1
    print "Passed. Both decoys were safe and the last pounce hit."
}' "$log"
