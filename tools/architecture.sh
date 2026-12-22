#!/bin/sh
# Capture matched views of generated rooms at playing resolution.
# After cargo build --release -p platypus --bin platypus:
#   tools/architecture.sh                  # all views
#   tools/architecture.sh Manor Gallery    # named views only
set -eu
cd "$(dirname "$0")/.."
game="${CARGO_TARGET_DIR:-target}/release/platypus"
out=$(mktemp -d "${TMPDIR:-/tmp}/platypus-architecture.XXXXXXXX")
echo "Screenshots and logs in $out"
export BEVY_ASSET_ROOT="$PWD" PLATYPUS_SAVE_DIR="$out/saves"
export PLATYPUS_OFFSCREEN=1 PLATYPUS_SAVE=off PLATYPUS_MUTE=1 PLATYPUS_MODE=play
# The generated-world branch of firedamp teleports the player on the
# first tick. Allow the light grid to settle before the screenshot
# (one second before exit), while the player still has the lamp.
unset PLATYPUS_WORLD
export PLATYPUS_SCENARIO=firedamp PLATYPUS_SCENARIO_SECS=2.35
while read -r name x y zoom hour seed; do
    if [ "$#" -gt 0 ]; then
        case " $* " in
            *" $name "*) ;;
            *) continue ;;
        esac
    fi
    echo "$name"
    # Capture combat rooms before knockback carries the camera away.
    duration=$PLATYPUS_SCENARIO_SECS
    case "$name" in
        Manor|Manor-night|Supper-2|Throne|Apothecary|Crypt|Mine) duration=1.75 ;;
        # Underground, wait for the player to take out the torch at 3.5s.
        Cistern) duration=4.83 ;; # before the wraith strikes
        Hoist|Seam|Loading|Pit|Hollow|Fissure) duration=5.85 ;;
    esac
    PLATYPUS_SCENARIO_SECS="$duration" PLATYPUS_SEED="$seed" PLATYPUS_HOUR="$hour" PLATYPUS_TP="$x,$y" PLATYPUS_ZOOM="$zoom" \
        PLATYPUS_SCREENSHOT="$out/$name.png" "$game" >"$out/$name.log" 2>&1
    test -s "$out/$name.png"
done <<'ROOMS'
Landing 169180 38346 2 22 1
Apothecary 173464 38514 2 20 1
Manor 169591 38184 4 16 1
Gallery 172656 38514 3 16 1
Library 169610 38346 3 16 1
Throne 172652 38322 2 16 1
Foyer 169165 38180 3 16 1
Council 173256 38514 3 16 1
Manor-night 169591 38184 3 23 1
Castle-night 172656 38514 3 23 1
Supper-2 118175 38280 3 16 2
Council-3 119696 38794 3 16 3
Library-2 118194 38442 3 21 2
Chapel 172145 38248 2 18 1
Crypt 169212 37420 3 23 1
Mine 169144 37268 3 23 1
Tomb 172534 37320 3 16 1
Hoist 169290 37274 3 23 1
Seam 164131 36447 4 23 1
Loading 168520 37204 3 23 1
Pit 169906 37204 3 23 1
Cistern 169190 37666 3 23 1
Hollow 162979 36917 3 23 1
Fissure 163171 36120 3 23 1
ROOMS
