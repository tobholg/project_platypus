#!/bin/sh
# Mr. Pell, the cook, in the manor's kitchen. No autosave.
#   tools/pell.sh          fight him, with normal controls and damage
#   tools/pell.sh low      the same, him half done with already
#   tools/pell.sh test     his charge, and every answer to it
set -eu
cd "$(dirname "$0")/.."
game="${CARGO_TARGET_DIR:-target}/release/platypus"
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE=off PLATYPUS_TITLE=0 PLATYPUS_MODE="${PLATYPUS_MODE:-play}"
export PLATYPUS_HOUR=22 PLATYPUS_VSYNC=1 PLATYPUS_ZOOM="${PLATYPUS_ZOOM:-3}"
export PLATYPUS_SCENARIO_SECS="${PLATYPUS_SCENARIO_SECS:-3600}"
export PLATYPUS_WORLD=medium PLATYPUS_SEED=173 PLATYPUS_SITE=haunted_mansion PLATYPUS_SCENARIO=frost
start="0:to kitchen -150;0:equip gold_longsword;0:give iron_shield 1;0.55:torch"
case "${1:-play}" in
    play) export PLATYPUS_STEPS="$start" ;;
    low) export PLATYPUS_STEPS="$start;0.6:hurt manor_cook 400" ;;
    test)
        logs=$(mktemp -d "${TMPDIR:-/tmp}/platypus-pell.XXXXXXXX")
        echo "Logs in $logs"
        export PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_VSYNC=0 PLATYPUS_CLOCK=60 PLATYPUS_SCENARIO=manor PLATYPUS_SCENARIO_SECS=14
        # NAME ANSWER HURT-FIRST; then what its log must hold (! : must not).
        run_case() {
            log="$logs/$1.log" name="$1"
            PLATYPUS_STEPS="$start;0:cook $2;1.5:hurt manor_cook $3;13:tally" "$game" >"$log" 2>&1 || { echo "$name: it fell over"; return 1; }
            shift 3
            for want in "$@"; do
                case "$want" in
                    !*) ! grep -Eq "${want#!}" "$log" || { echo "$name: '${want#!}'"; return 1; } ;;
                    *) grep -Eq "$want" "$log" || { echo "$name: no '$want'"; return 1; } ;;
                esac
            done
            echo "$name: well"
        }
        bad="$logs/bad"
        (run_case stands none 1 'cook: Bellow' 'cook: Run' 'cook: caught' 'cook: Stuck' || touch "$bad") &
        (run_case jumps jump 1 'cook: Run' 'cook: Stuck' '!cook: caught' || touch "$bad") &
        (run_case dashes dash 1 'cook: Run' 'cook: Stuck' '!cook: caught' || touch "$bad") &
        (run_case parries parry 1 'cook: Run' 'cook: Reel' '!cook: caught' || touch "$bad") &
        wait
        (run_case comes_back jump 700 'cook: Run' 'cook: Wrench' 'cook: Stuck' || touch "$bad") &
        wait
        [ ! -e "$bad" ]
        exit ;;
    *) echo "tools/pell.sh [play|low|test]" >&2; exit 2 ;;
esac
exec "$game"
