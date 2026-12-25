#!/bin/sh
# Fight a wraith, with normal controls and damage. No autosave.
#   tools/wraith.sh chain        in the manor's long gallery
#   tools/wraith.sh frost        in the manor's cistern, on the ice
#   tools/wraith.sh hall KIND    in a bare stone hall (chain, frost)
#   tools/wraith.sh test         every attack and every answer to it; walking
#                                through one; how they die; the bride's look
set -eu
cd "$(dirname "$0")/.."
game="${CARGO_TARGET_DIR:-target}/release/platypus"
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE=off PLATYPUS_TITLE=0 PLATYPUS_MODE="${PLATYPUS_MODE:-play}"
export PLATYPUS_HOUR=22 PLATYPUS_VSYNC=1 PLATYPUS_ZOOM="${PLATYPUS_ZOOM:-3}"
export PLATYPUS_SCENARIO_SECS="${PLATYPUS_SCENARIO_SECS:-3600}"
manor() {
    export PLATYPUS_WORLD=medium PLATYPUS_SEED=173 PLATYPUS_SITE=haunted_mansion
    export PLATYPUS_STEPS="0:go $1;0:equip gold_longsword;0:give iron_shield 1;0.55:torch"
}
hall() {
    export PLATYPUS_WORLD=arena PLATYPUS_ARENA=flat PLATYPUS_SCENARIO=wraith PLATYPUS_KIND="$1_wraith"
}
case "${1:-chain}" in
    chain) manor "1290 1176"; export PLATYPUS_SCENARIO=frost ;;
    frost) manor "1110 504"; export PLATYPUS_SCENARIO=frost ;;
    hall) hall "${2:-chain}"; export PLATYPUS_YOU=play ;;
    test)
        logs=$(mktemp -d "${TMPDIR:-/tmp}/platypus-wraith.XXXXXXXX")
        echo "Logs in $logs"
        export PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_VSYNC=0 PLATYPUS_CLOCK=60
        # NAME KIND ATTACK ANSWER SECS WHAT-ITS-LOG-MUST-HOLD...
        run_case() {
            log="$logs/$1.log" name="$1"
            (hall "$2"; PLATYPUS_DO="$3" PLATYPUS_YOU="$4" PLATYPUS_SCENARIO_SECS="$5" "$game" >"$log" 2>&1) || { echo "$name: it fell over"; return 1; }
            shift 5
            for want in "$@"; do
                grep -Eq "wraith: $want" "$log" || { echo "$name: no '$want'"; return 1; }
            done
            ! grep -q "struck while they were frozen" "$log" || { echo "$name: struck while frozen"; return 1; }
            echo "$name: well"
        }
        # NAME HOW-THEY-TAKE-IT WHAT-ITS-LOG-MUST-HOLD WHAT-IT-MUSTN'T
        bride_case() {
            log="$logs/$1.log" name="$1"
            PLATYPUS_WORLD=arena PLATYPUS_ARENA=chapel PLATYPUS_SCENARIO=bride PLATYPUS_VERSE=2 PLATYPUS_ACT=look PLATYPUS_BRIDE="$2" PLATYPUS_SCENARIO_SECS=20 "$game" >"$log" 2>&1 || { echo "$name: it fell over"; return 1; }
            grep -Eq "bride: t .* $3" "$log" || { echo "$name: no '$3'"; return 1; }
            ! grep -Eq "bride: t .* $4" "$log" || { echo "$name: '$4'"; return 1; }
            echo "$name: well"
        }
        # Down through the manor from it, past the old lady in the parlour:
        # it's after them, never her.
        follow_case() {
            log="$logs/$1.log" name="$1"
            PLATYPUS_WORLD=medium PLATYPUS_SEED=173 PLATYPUS_SITE=haunted_mansion PLATYPUS_SCENARIO=manor PLATYPUS_SCENARIO_SECS=25 \
                PLATYPUS_STEPS="0:go 1290 1176;3:go $2 1024;7:tally;9:go $3 1024;12:tally;15:tally;18:tally;21:tally;24:tally" "$game" >"$log" 2>&1 || { echo "$name: it fell over"; return 1; }
            [ "$(grep -c "a wraith at .* after them" "$log")" -ge 6 ] || { echo "$name: it lost them"; return 1; }
            ! grep -q "a wraith at .* after guest" "$log" || { echo "$name: after the old lady"; return 1; }
            echo "$name: well"
        }
        hit='[1-9][0-9]* lost in all'
        none=' *0 lost in all'
        bad="$logs/bad"
        # Four at a time.
        (run_case lash chain raise stand 9 't .* drag' 't .* rake' "$hit" || touch "$bad") &
        (run_case lash_cut chain raise cut 9 't .* drag' 't .* snap' "$none" || touch "$bad") &
        (run_case sweep chain whirl crowd 9 't .* sweep' "$hit" || touch "$bad") &
        (run_case haul chain haul stand 9 't .* bite' 't .* haul' "$hit" || touch "$bad") &
        wait
        (run_case roof chain tug stand 9 't .* tug' "$hit" || touch "$bad") &
        (run_case wall chain drive stand 9 't .* under' 't .* burst' "$hit" || touch "$bad") &
        (run_case lash_parry chain raise parry 9 't .* hurt' "$none" || touch "$bad") &
        (PLATYPUS_CHAINS=0 run_case loose chain '' stand 9 't .* pounce' 't .* pant' "$hit" || touch "$bad") &
        wait
        (run_case breath frost inhale stand 9 't .* breathe' "$hit" || touch "$bad") &
        (run_case unstopped frost inhale strike 9 't .* breathe' "$hit" || touch "$bad") &
        (run_case spear frost aim stand 9 't .* thrust' "$hit" || touch "$bad") &
        (run_case spear_parry frost aim parry 9 't .* snap' "$none" || touch "$bad") &
        wait
        (run_case haul_parry chain haul parry 9 't .* hurt' "$none" || touch "$bad") &
        (run_case wall_parry chain drive parry 9 't .* hurt' "$none" || touch "$bad") &
        (run_case wall_frost frost drive stand 16 't .* under' 't .* burst' "$hit" || touch "$bad") &
        (run_case raise_unstopped chain raise strike 9 't .* rake' "$hit" || touch "$bad") &
        wait
        (run_case through chain none through 7 't .* terrified' 't .* over it, after 0\.[89]' 'terrified 1 times' "$hit" || touch "$bad") &
        (run_case dashed chain none dive 3 'terrified 0 times' "$none" || touch "$bad") &
        (run_case spared chain '' through 14 't .* terrified' "$hit" || touch "$bad") &
        (run_case spared_frost frost '' through 14 't .* terrified' "$hit" || touch "$bad") &
        wait
        (run_case dies chain none kill 6 't .* torn apart; lights out .0\.9' 'gone; lights out \[\]' || touch "$bad") &
        (run_case shatters frost none kill 6 't .* torn apart; lights out .0\.9' 'gone; lights out \[\]' || touch "$bad") &
        (bride_case look stand 'TERRIFIED' 'STRUCK by her cold' || touch "$bad") &
        (bride_case look_away away 'rest \(.* of look' 'TERRIFIED' || touch "$bad") &
        wait
        (follow_case follows_down 1200 1420 || touch "$bad") &
        (follow_case follows_along 1040 1240 || touch "$bad") &
        wait
        [ ! -e "$bad" ]
        exit ;;
    *) sed -n 's/^#   //p' "$0" >&2; exit 2 ;;
esac
exec "$game"
