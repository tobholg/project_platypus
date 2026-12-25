#!/bin/sh
# Stand on the cistern ice with normal controls and damage. No autosave.
set -eu
cd "$(dirname "$0")/.."
game="${CARGO_TARGET_DIR:-target}/release/platypus"
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE=off PLATYPUS_TITLE=0 PLATYPUS_MODE=play
export PLATYPUS_WORLD=medium PLATYPUS_SEED=173 PLATYPUS_SITE=haunted_mansion PLATYPUS_HOUR=22
export PLATYPUS_SCENARIO=frost PLATYPUS_SCENARIO_SECS="${PLATYPUS_SCENARIO_SECS:-3600}"
export PLATYPUS_ZOOM="${PLATYPUS_ZOOM:-3}" PLATYPUS_VSYNC=1
export PLATYPUS_STEPS="0:go 1110 504;0:equip gold_longsword;0:give iron_shield 1;0.55:torch"
case "${1:-play}" in
    play) ;;
    dev) export PLATYPUS_MODE=dev ;;
    test)
        logs=$(mktemp -d "${TMPDIR:-/tmp}/platypus-frost.XXXXXXXX")
        echo "Frost Wraith logs in $logs"
        export PLATYPUS_SCENARIO=manor PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_VSYNC=0 PLATYPUS_CLOCK=60
        run_case() {
            log="$logs/$1.log"
            PLATYPUS_STEPS="$PLATYPUS_STEPS;0.6:tally;1:at 1240 532;1.35:tally;2.75:tally;$2" PLATYPUS_SCENARIO_SECS="$3" "$game" >"$log" 2>&1
            grep -q 'SUMMARY scenario=manor' "$log"
            grep -q 'frost_wraith .*wake' "$log"
            grep -q 'frost_wraith .*wind' "$log"
        }
        run_case parry '2.99:guard;3.45:lower;3.55:tally;5.8:tally;6.1:tally;6.4:tally;6.7:tally' 7
        grep -q 'frost_wraith .*hurt' "$log"
        # The guard should turn back the chain without losing health.
        # Leave the following breath unguarded.
        awk '/manor: t 5.8 tally/ {exit} / [1-9][0-9]* lost;/ {exit 1}' "$log"
        grep -q 'frost_wraith .*breathe' "$log"
        run_case cut '2.93:attack;3.2:tally;3.5:tally;3.8:stop;3.85:tally' 4
        grep -q 'frost_wraith .*hurt' "$log"
        run_case unguarded '3.3:tally;3.7:tally;4:tally;4.3:tally;4.7:tally' 5
        grep -q 'frost_wraith .*hold' "$log"
        grep -q 'frost_wraith .*rake' "$log"
        grep -Eq ' [1-9][0-9]* lost;' "$log"
        echo "Emergence, parry, blade contact, grab and breath checks passed"
        exit 0 ;;
    *) echo "Usage: $0 [play|dev|test]" >&2; exit 2 ;;
esac
exec "$game"
