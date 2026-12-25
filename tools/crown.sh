#!/bin/sh
# A fresh visit to the citadel throne room. No save, ordinary controls.
set -eu
cd "$(dirname "$0")/.."
game="${CARGO_TARGET_DIR:-target}/release/platypus"
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE=off PLATYPUS_MODE=play PLATYPUS_TITLE=0
export PLATYPUS_WORLD=medium PLATYPUS_SEED=173 PLATYPUS_SITE=ruined_citadel PLATYPUS_VSYNC=1
export PLATYPUS_SCENARIO=crown PLATYPUS_SCENARIO_SECS="${PLATYPUS_SCENARIO_SECS:-3600}" PLATYPUS_ZOOM="${PLATYPUS_ZOOM:-3}"
export PLATYPUS_STEPS="0:go 1524 1152;0:equip gold_longsword;0:give iron_shield 1;0.55:torch"
case "${1:-play}" in
  play) ;;
  dev) export PLATYPUS_MODE=dev ;;
  phase2) export PLATYPUS_STEPS="$PLATYPUS_STEPS;0.65:hurt dread_knight 713" ;;
  test)
    log=$(mktemp "${TMPDIR:-/tmp}/platypus-crown.XXXXXXXX")
    echo "Crown test log in $log"
    export PLATYPUS_SCENARIO=crown_test PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_VSYNC=0 PLATYPUS_CLOCK=60
    # Put staging across the path of both the overhand swing and the
    # gravity spell. A loose head must come back down through the boards.
    samples=$(awk 'BEGIN { for (i = 12; i <= 127; i++) { if (i == 80) printf ";8:hurt dread_knight 713"; printf ";%.1f:tally", i/10 } }')
    export PLATYPUS_STEPS="$PLATYPUS_STEPS;1:stamp platform 1510 1220 340 4;1.1:count platform 1510 1220 340 4$samples"
    PLATYPUS_SCENARIO_SECS=13 "$game" >"$log" 2>&1
    grep -q '1360 of 1360 are platform' "$log"
    grep -q 'dread_knight .*hp reach_hold' "$log"
    grep -q 'dread_knight .*bare_rend' "$log"
    grep -q 'dread_knight .*bare_summon_hold' "$log"
    awk -F 'y=' '
      /flail whirl / && $2 > 1233 { raised = 1 }
      /flail rest / && raised && $2 < 1200 { landed = 1 }
      /flail gravity / && $2 > 1233 { lifted = 1 }
      /flail gravity / && lifted && $2 < 1200 { dropped = 1 }
      END { if (!(landed && dropped)) exit 1 }
    ' "$log"
    grep -q 'SUMMARY scenario=crown_test' "$log"
    echo "Citadel casting, crown opening, slam and gravity platform checks passed"
    exit 0 ;;
  *) echo "Usage: $0 [play|dev|phase2|test]" >&2; exit 2 ;;
esac
exec "$game"
