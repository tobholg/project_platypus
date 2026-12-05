#!/bin/zsh
# The performance benchmark: repeatable runs of the game with no window,
# uncapped, their SURVEY lines kept and summed up (median and spread).
#
#   tools/perf/bench.sh <label> <run> [repeats=5]
#   tools/perf/bench.sh <label> all            every run below but the profiles
#   tools/perf/ab.sh "<label> <label>" "<run> <run>" [rounds=5]
#                                              labels taking turns, run by run
#                                              (their binaries built already)
#   tools/perf/summary.py <label> [<label>]    one label, or before against after
#
# (<run> `build`: only builds the label's binary from the working tree.)
#
# Runs:
#   mature-idle   the mature save, standing where it was saved
#   mature-move   the mature save, running right (streams the world in)
#   fresh-spawn   a new large world at the start
#   fresh-cave    a new large world, in a cave      fresh-deep: far down
#   first-save    the mature save: a save asked for 15 s in, the natural
#                 autosave at 60 s left out; what it cost in the frame
#   first-save-reused   as first-save, on the copy the last run saved to
#                 (never refreshed from the master)
#   autosave      the mature save left to its own first autosave (60 s)
#   aged-idle     the aged world (see `age`), stood in a cave by the start
#   murk-death    a cave murk summoned in a real cave and shot dead
#   profile-mature, profile-aged, profile-fresh   the per-system profile
#                 (--features spikes)
#   age           makes the aged world, if there's none: a new large world
#                 (seed 1) hopped through underground for 400 s and saved to
#                 $PERF_HOME/master-aged/aged (about 18 000 changed chunks
#                 and 1 700 creatures; timing decides the details, so one is
#                 made once and shared between machines, not remade)
#
# The mature save is never run itself: every run works on a copy of
# $PERF_HOME/master/large-1 (rsync'd back to the master's state first).
# Results: $PERF_HOME/results/<label>/<run>.txt (the SURVEY lines) and
# <run>-<n>.log. The binary is built from the working tree as it is.
set -e
PERF_HOME=${PERF_HOME:-$HOME/Projects/platypus-perf}
REPO=${0:A:h:h:h}
label=$1; run=$2; reps=${3:-5}
[[ -n $label && -n $run ]] || { sed -n '2,25p' $0; exit 2 }
out=$PERF_HOME/results/$label
mkdir -p $out $PERF_HOME/work $PERF_HOME/bin

if [[ $run == all ]]; then
  for r in mature-idle mature-move aged-idle fresh-spawn fresh-cave fresh-deep first-save murk-death; do $0 $label $r $reps; done
  exit 0
fi

# The binary: built once a label (plain, or with the profiler in a target
# folder of its own, so switching doesn't rebuild Bevy each time).
kind=plain; [[ $run == profile-* ]] && kind=spikes
bin=$PERF_HOME/bin/platypus-$label-$kind
if [[ ! -x $bin ]]; then
  if [[ $kind == spikes ]]; then
    (cd $REPO && CARGO_TARGET_DIR=$REPO/target/spikes cargo build --release -p platypus --features spikes) && cp $REPO/target/spikes/release/platypus $bin
  else
    (cd $REPO && cargo build --release -p platypus) && cp $REPO/target/release/platypus $bin
  fi
  (cd $REPO && git log -1 --format='%h %s' && git status --short) > $out/built-from-$kind.txt
fi

[[ $run == build ]] && exit 0

copy() { # a work copy of a master save (the mature one, or `aged`), as the master is
  local from=${2:-master/large-1}
  mkdir -p $PERF_HOME/work/$1
  rsync -a --delete $PERF_HOME/$from/ $PERF_HOME/work/$1/${from:t}/
  chmod -R u+w $PERF_HOME/work/$1
}
mature() { echo PLATYPUS_SAVE_DIR=$PERF_HOME/work/$1 PLATYPUS_SAVE=large-1 }
aged() { copy aged master-aged/aged; echo PLATYPUS_SAVE_DIR=$PERF_HOME/work/aged PLATYPUS_SAVE=aged PLATYPUS_SURVEY_AT=cave }

if [[ $run == age ]]; then
  [[ -d $PERF_HOME/master-aged/aged ]] && { echo "there is an aged world already: $PERF_HOME/master-aged/aged"; exit 0 }
  mkdir -p $PERF_HOME/master-aged
  env PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_SCENARIO=idle PLATYPUS_SCENARIO_SECS=400 PLATYPUS_SURVEY_MOVE=age PLATYPUS_MODE=dev PLATYPUS_SEED=1 PLATYPUS_SAVE_DIR=$PERF_HOME/master-aged PLATYPUS_SAVE=aged $bin > $out/age.log 2>&1
  grep -aE 'SURVEY-WORLD|save: saved' $out/age.log | tail -2
  chmod -R a-w $PERF_HOME/master-aged
  exit 0
fi

# (BENCH_FROM=n: repeats numbered from n and added to what's there: how
# ab.sh takes turns between labels.)
from=${BENCH_FROM:-1}
[[ -n $BENCH_FROM ]] || : > $out/$run.txt
for i in $(seq $from $((from + reps - 1))); do
  envs=(PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_SCENARIO=idle PLATYPUS_SCENARIO_SECS=36)
  case $run in
    mature-idle)    copy bench; envs+=($(mature bench)) ;;
    mature-move)    copy bench; envs+=($(mature bench) PLATYPUS_SURVEY_MOVE=run) ;;
    fresh-spawn)    ;;
    fresh-cave)     envs+=(PLATYPUS_SURVEY_AT=cave) ;;
    fresh-deep)     envs+=(PLATYPUS_SURVEY_AT=deep) ;;
    first-save)     copy bench; envs+=($(mature bench) PLATYPUS_SAVE_AT=15 PLATYPUS_SCENARIO_SECS=25) ;;
    first-save-reused) [[ -d $PERF_HOME/work/reused/large-1 ]] || copy reused
                    envs+=($(mature reused) PLATYPUS_SAVE_AT=15 PLATYPUS_SCENARIO_SECS=25) ;;
    autosave)       copy bench; envs+=($(mature bench) PLATYPUS_SCENARIO_SECS=70) ;;
    aged-idle)      envs+=($(aged)) ;;
    murk-death)     envs=(PLATYPUS_OFFSCREEN=1 PLATYPUS_MUTE=1 PLATYPUS_SCENARIO=cavemurk PLATYPUS_SURVEY_AT=cave CAVEMURK_SHOOT=60 PLATYPUS_SURVEY_WARM=4 PLATYPUS_SURVEY_WINDOW=21,29 PLATYPUS_SCENARIO_SECS=${MURK_SECS:-40}) ;;
    profile-mature) copy bench; envs+=($(mature bench) PLATYPUS_PROFILE=10 PLATYPUS_PROFILE_TOP=40) ;;
    profile-aged)   envs+=($(aged) PLATYPUS_PROFILE=10 PLATYPUS_PROFILE_TOP=40) ;;
    profile-fresh)  envs+=(PLATYPUS_SURVEY_AT=cave PLATYPUS_PROFILE=10 PLATYPUS_PROFILE_TOP=40) ;;
    *) echo "no run called $run"; exit 2 ;;
  esac
  log=$out/$run-$i.log
  load=$(sysctl -n vm.loadavg | awk '{ print $2 }')
  env $envs $bin > $log 2>&1 || echo "run $i: exit $?"
  {
    grep -E '^SURVEY' $log | sed "s/^/$i /"
    echo "$i LOAD $load"
    grep -aE "cavemurk: t .* it's gone" $log | sed -E "s/.*cavemurk: t ([0-9.]+).*/$i GONE \\1/"
    grep -E 'save: saved' $log | sed -E "s/.*save: saved/$i SAVE/"
    echo "$i WAY $(grep -c 'way: a .* search took' $log) $(grep -oE 'search took [0-9.]+' $log | awk '{ if ($3 > m) m = $3 } END { print m + 0 }')"
    grep -E 'ERROR|panicked' $log | cut -c1-300 | sed "s/^/$i ERROR /" >&2
    grep -E 'profile over' $log | sed -E "s/.*profile over/$i PROFILE/"
  } >> $out/$run.txt
  echo "load $load  $(grep -E "^$i SURVEY " $out/$run.txt | cut -c1-130)"
done
