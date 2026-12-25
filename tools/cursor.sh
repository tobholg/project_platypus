#!/bin/sh
# The cursor over what can be used, all about the haunted manor: what it
# shows there, and that a click does it. Silent, no window.
#   tools/cursor.sh
set -eu
cd "$(dirname "$0")/.."
game="${CARGO_TARGET_DIR:-target}/release/platypus"
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE=off PLATYPUS_TITLE=0 PLATYPUS_HOUR=22
export PLATYPUS_WORLD=medium PLATYPUS_SEED=173 PLATYPUS_SITE=haunted_mansion PLATYPUS_SCENARIO=manor
export PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_VSYNC=0 PLATYPUS_CLOCK=60
logs=$(mktemp -d "${TMPDIR:-/tmp}/platypus-cursor.XXXXXXXX")
echo "Logs in $logs"
# NAME, then of each place: what, where to stand, where to point (the
# manor's own cells), what's shown, and `click` or `-`.
tour() {
    log="$logs/$1.log" steps="0.3:torch" n=0
    shift
    for r in "$@"; do
        # shellcheck disable=SC2086
        set -- $r
        t=$((n * 25 / 10)) h=$((n * 25 % 10))
        steps="$steps;$t.$h:go $2 $3;$((t + 1)).${h}5:at $4 $5;$((t + 1)).${h}9:shows $6 $1"
        [ "$7" = click ] && steps="$steps;$((t + 2)).${h}0:use $4 $5"
        n=$((n + 1))
    done
    PLATYPUS_SCENARIO_SECS=$((n * 25 / 10 + 1)) PLATYPUS_STEPS="$steps" "$game" >"$log" 2>&1 || echo "it fell over" >>"$log"
}
tour ground "door 1240 1024 1266 1050 use -" "door_far 1150 1024 1266 1050 use-far -" "wall 1130 1024 1100 1060 none -" "barred 570 1024 546 1050 use click" "rules 1130 1024 1144 1069 read click" "harpsichord 1580 1120 1608 1132 use click" &
tour upper "bed 715 1176 700 1183 use click" "far_page 640 1398 580 1402 read-far -" "bell 640 1398 612 1412 use click" "hook 1995 1176 2006 1204 take click" "diary 715 1176 726 1186 read click" &
tour under "tomb_behind_the_wall 190 936 88 948 none -" "tomb 120 936 88 948 use click" "honoria 850 1024 884 1040 talk -" "chest 1270 456 1270 461 use click" &
wait
bad=0
if grep -aE "cursor: .*, not|fell over|panicked" "$logs"/*.log; then bad=1; fi
[ "$(cat "$logs"/*.log | grep -ac 'cursor: .*, well')" = 15 ] || { echo "not everything was looked at"; bad=1; }
for want in "a bar lifted" "reading house_rules" "the music stops" "bed: checkpoint" "the bell, 1" "key's taken off" "reading diary" "tomb: open"; do
    grep -aq "$want" "$logs"/*.log || { echo "a click did nothing: no '$want'"; bad=1; }
done
[ $bad = 0 ] && echo "all well"
exit $bad
