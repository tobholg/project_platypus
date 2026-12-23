#!/bin/sh
# No saves. 'solo' for the player alone, 'pack' for an ambush.
set -eu
cd "$(dirname "$0")/.."
case "${1:-zombie}" in
  reel) export PLATYPUS_ZOMBIE=reel PLATYPUS_SCENARIO_SECS=6.2 ;;
  zombie|crimson|pack|solo) export PLATYPUS_ZOMBIE="${1:-zombie}" ;;
  *) echo "Usage: $0 [zombie|crimson|pack|solo|reel]" >&2; exit 2 ;;
esac
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE=off PLATYPUS_MODE="${PLATYPUS_MODE:-play}"
export PLATYPUS_WORLD=arena PLATYPUS_ARENA=flat PLATYPUS_ZOOM="${PLATYPUS_ZOOM:-4}"
export PLATYPUS_HOUR="${PLATYPUS_HOUR:-0}" PLATYPUS_SCENARIO=restless PLATYPUS_VSYNC=1
export PLATYPUS_SCENARIO_SECS="${PLATYPUS_SCENARIO_SECS:-3600}"
unset PLATYPUS_SPAWN
exec "${CARGO_TARGET_DIR:-target}/release/platypus"
