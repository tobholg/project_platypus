#!/bin/sh
# Build with cargo build --release -p platypus --bin platypus.
# Start on the guardroom floor. Ordinary controls, damage and dialogue.
set -eu
cd "$(dirname "$0")/.."
game="${CARGO_TARGET_DIR:-target}/release/platypus"
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE=off PLATYPUS_MODE=play PLATYPUS_TITLE=0
export PLATYPUS_WORLD=small PLATYPUS_SEED=173 PLATYPUS_SITE=haunted_mansion PLATYPUS_VSYNC=1
export PLATYPUS_SCENARIO=strake PLATYPUS_SCENARIO_SECS="${PLATYPUS_SCENARIO_SECS:-3600}" PLATYPUS_ZOOM="${PLATYPUS_ZOOM:-3}"
export PLATYPUS_STEPS="0:to strake 190;0:equip silver_longsword;0:give iron_shield 1"
case "${1:-play}" in
  play) ;;
  phase2) export PLATYPUS_STEPS="$PLATYPUS_STEPS;0.3:note strake:challenge;0.55:torch;0.65:hurt guard_captain 1600" ; exec "$game" ;;
  story) export PLATYPUS_STEPS="$PLATYPUS_STEPS;0:note read:orders" ;;
  flail) export PLATYPUS_STEPS="$PLATYPUS_STEPS;0:equip strake_flail" ;;
  dev) export PLATYPUS_MODE=dev ;;
  test)
    logs=$(mktemp -d "${TMPDIR:-/tmp}/platypus-strake.XXXXXXXX")
    echo "Strake test logs in $logs"
    export PLATYPUS_SCENARIO=manor PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_VSYNC=0 PLATYPUS_CLOCK=60
    run_case() {
      log="$logs/$1.log"
      PLATYPUS_STEPS="0:to strake 90;$2;$(( $3 - 1 )):count door_open 1840 256 8 48" PLATYPUS_SCENARIO_SECS=$3 "$game" >"$log" 2>&1
      test "$(grep -c 'Strake relinquished' "$log")" -eq 1
      grep -Eq '[1-9][0-9]* of 384 are door_open' "$log"
      grep -q 'strake:gift' "$log"
      grep -q 'SUMMARY scenario=manor' "$log"
    }
    run_case story '0:note read:orders;4:say 1;10:say 1;16:tally;17:note bride_freed;18:tally' 19
    grep -q 'guard_captain .*empty still' "$log"
    grep -q 'strake:pass' "$log"
    run_case spare '1:hurt guard_captain 5000;2:tally;5:tally;6:tally' 7
    grep -q 'guard_captain .*yield' "$log"
    grep -q 'strake:pass' "$log"
    run_case kill '1:hurt guard_captain 5000;2:tally;3:hurt guard_captain 120;4:tally;5:tally' 6
    grep -q 'guard_captain .*yield' "$log"
    if grep -q 'strake:pass' "$log"; then exit 1; fi
    log="$logs/charge.log"
    PLATYPUS_STEPS="0:to strake 190;1:note strake:challenge;2:tally;2.35:tally;2.65:tally;2.8:tally;2.9:tally;3.1:tally;3.3:tally;3.5:tally;4:tally" PLATYPUS_SCENARIO_SECS=5 "$game" >"$log" 2>&1
    grep -q 'guard_captain .*brace' "$log"
    grep -q 'guard_captain .*rush' "$log"
    grep -q 'guard_captain .*skid' "$log"
    # On this seed the player starts to his right. One shoulder hit
    # shoves them forward and Strake must finish on the far side.
    awk -F '[(),]' '
      /at \(.* lost;/ {
        player = $2 + 0
        if (!start) start = player
        if ($5 + 0 > 20) exit 1
        if ($5 + 0 == 20 && player > start + 10) shoved = 1
      }
      /guard_captain .*skid/ && shoved && $2 > player + 30 { passed = 1 }
      END { if (!passed) exit 1 }
    ' "$log"
    log="$logs/parry.log"
    PLATYPUS_STEPS="0:to strake 190;0:equip silver_longsword;0:give iron_shield 1;1:note strake:challenge;1.11:walk a;1.19:walk -;2.5:guard;2.65:tally;2.9:tally;3.1:lower;3.3:tally" PLATYPUS_SCENARIO_SECS=4 "$game" >"$log" 2>&1
    grep -q 'guard_captain .*hurt' "$log"
    grep -q ' 0 lost;' "$log"
    if grep -Eq ' [1-9][0-9]* lost;' "$log"; then exit 1; fi
    echo "Story, mercy, lethal, charge and parry checks passed"
    exit 0 ;;
  *) echo "Usage: $0 [play|story|phase2|flail|dev|test]" >&2; exit 2 ;;
esac
export PLATYPUS_STEPS="$PLATYPUS_STEPS;0.55:torch"
exec "$game"
