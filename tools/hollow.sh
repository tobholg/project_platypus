#!/bin/sh
# Build once with cargo build --release -p platypus --bin platypus
# tools/hollow.sh         playable cave, one hour, no saves
# tools/hollow.sh dev     same cave, developer kit and tools
# tools/hollow.sh scent   start within smelling distance, no scripted input
# tools/hollow.sh test    scripted lure, mining, scent and traversal checks
set -eu
cd "$(dirname "$0")/.."
game="${CARGO_TARGET_DIR:-target}/release/platypus"
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE=off PLATYPUS_MODE=play
export PLATYPUS_WORLD=arena PLATYPUS_ARENA=cave PLATYPUS_ZOOM=4
unset PLATYPUS_SPAWN
case "${1:-play}" in
  play|dev)
    if [ "${1:-play}" = dev ]; then export PLATYPUS_MODE=dev; fi
    export PLATYPUS_SCENARIO=hollow PLATYPUS_VSYNC=1
    exec "$game" ;;
  scent)
    export PLATYPUS_SCENARIO=hollow_scent PLATYPUS_VSYNC=1 PLATYPUS_SCENARIO_SECS="${PLATYPUS_SCENARIO_SECS:-3600}"
    exec "$game" ;;
  test)
    export PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_HOUR=12 ;;
  *) echo "Usage: $0 [play|dev|scent|test]" >&2; exit 2 ;;
esac
logs=$(mktemp -d "${TMPDIR:-/tmp}/platypus-hollow.XXXXXXXX")
echo "Hollow test logs in $logs"
run_scene() {
    PLATYPUS_SCENARIO="hollow_$1" PLATYPUS_SCENARIO_SECS="$2" "$game" >"$logs/$1" 2>&1
    grep 'hollow: ' "$logs/$1" | sed 's/^.*hollow: //'
}
run_scene test 20
awk '
/hollow: real pick/ {mined=1}
/hollow: t / {
    sub(/^.*hollow: t /,"")
    gsub(/Vec2\(|,|\)/,"")
    if (!start) start=$10
    if (mined && $2=="knock") answer=1
    if ($2=="leap") {
        n++
        if (n==1 && $7>140) pick=1
        if (n==2 && $7>40 && $7<120) lure=1
        if (n==3 && answer && $7>=-1 && $7<=12) attack=1
    }
    if ($2=="recover" && n==1 && $4>130) crossed=1
    if (n<3 && $10<start) early=1
    if (attack && $10<start) hurt=1
}
END {
    if (!pick || !crossed || !lure || !attack || early || !hurt) exit 1
    print "Passed. Two safe decoys, real pick stroke, answering knocks and a hit."
}' "$logs/test"
run_scene scent 8
awk '
/hollow: t / {
    sub(/^.*hollow: t /,"")
    gsub(/Vec2\(|,|\)/,"")
    if (!start) start=$10
    if ($2=="sniff" && !sniff) sniff=$4
    if (sniff && $2=="creep") creep=1
    if (creep && $2=="rake" && $4<sniff-12) reached=1
    if (!reached && $10<start) early=1
    if (reached && $10<start) hurt=1
}
END {
    if (!hurt || early) exit 1
    print "Passed. Quiet prey drew a sniff and a slow approach before the rake."
}' "$logs/scent"
run_scene climb 12
grep -q 'grip Some(Vec2(1.0, 0.0))' "$logs/climb"
grep -q 'grip Some(Vec2(0.0, 1.0))' "$logs/climb"
awk '
/hollow: real pick/ {pick=1}
/hollow: t / {
    sub(/^.*hollow: t /,"")
    if (!hp) hp=$10
    if (pick && $2=="leap") drop=1
    if (drop && $2!="leap" && $2!="recover") drop=0
    if (drop && $10<hp) hit=1
}
END {if(!hit) exit 1}' "$logs/climb"
echo "Passed. Climbed the wall, crossed the ceiling and hit the miner from above."
# A brief real walk crosses the occupied tunnel. It must hear the step
# below, emerge, then land a hit. A hit through rock would fail this.
run_scene under 8
awk '
/hollow: t / {
    sub(/^.*hollow: t /,"")
    gsub(/Vec2\(|,|\)/,"")
    if (!hp) hp=$10
    if ($2=="crawl" && $5 < -45 && $1 < 2.5) heard=1
    if (heard && $5 > -24 && ($2=="leap" || $2=="rake")) out=1
    if ($10<hp && !out) early=1
    if (out && $10<hp) hit=1
}
END {if(!hit || early) exit 1}' "$logs/under"
echo "Passed. Heard a short walk through the roof and attacked after coming up."
run_scene corner 7
awk '
/hollow: grip Some\(Vec2\(0.0, 1.0/ {roof=1}
/hollow: grip Some\(Vec2\(1.0, 0.0/ && roof {wall=1}
/hollow: grip None/ && wall {floor=1}
/hollow: t / && floor {
    sub(/^.*hollow: t /,"")
    gsub(/Vec2\(|,|\)/,"")
    if ($4 < 132 && $5 < 18) clear=1
}
END {if(!clear) exit 1}' "$logs/corner"
echo "Passed. Traversed the ceiling, descended the right wall and left the corner."
