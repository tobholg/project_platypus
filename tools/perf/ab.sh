#!/bin/zsh
# Before against after, fairly: the labels take turns, one repeat of each
# run at a time, so a machine warming up or busy for a while slows them all
# alike. Each label's binary is there already (`bench.sh <label> build`
# with the working tree at that label's commit).
#
#   tools/perf/ab.sh "<label> <label> ..." "<run> <run> ..." [rounds=5]
set -e
PERF_HOME=${PERF_HOME:-$HOME/Projects/platypus-perf}
labels=(${=1}); runs=(${=2}); rounds=${3:-5}
[[ -n $labels && -n $runs ]] || { sed -n '2,8p' $0; exit 2 }
for l in $labels; do
  [[ -x $PERF_HOME/bin/platypus-$l-plain ]] || { echo "no binary for $l: build it first"; exit 2 }
  for r in $runs; do mkdir -p $PERF_HOME/results/$l; : > $PERF_HOME/results/$l/$r.txt; done
done
for i in $(seq 1 $rounds); do
  for r in $runs; do
    for l in $labels; do
      echo -n "$l $r: "
      BENCH_FROM=$i ${0:A:h}/bench.sh $l $r 1
    done
  done
done
echo AB-DONE
