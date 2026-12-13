#!/bin/bash
set -euo pipefail
# Use separate fresh directories beside J43 for each CNB. Keep builds off the timed host.
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir close46;cd close46
cp "$tools"/{SCOPE.md,change.py,retirement.rs,prepare.sh} .
case "$2" in
    pu5)
        cp "$tools"/{probe.py,probe.sh,guard.sh} .
        bash probe.sh anchor
        bash probe.sh bound
        echo 0 >probe.rc
        bash prepare.sh pu5
        bash guard.sh
        echo 0 >guard.rc
        set -eu
        for f in guard.rc probe.rc saw-{anchor,bound,retired} checked out/{pre-*,inspected-*,retired,bound}.tree out/{probe-*,guard}.id out/seen-*.txt out/guards.txt;do
          test -s "$f"
          printf '## %s\n' "$f"
          cat "$f"
        done >out/correctness.txt
        grep -hE 'Running |Finished ' out/guards.log out/test-{anchor,bound,retired}.log|sed -E 's/ \([^)]*(target-probe)/ (\1/g' >>out/correctness.txt
        ;;
    iqu)
        cp "$tools"/{plan.md,release.sh,link.sh,time.sh} .
        bash prepare.sh iqu
        bash release.sh;echo 0 >build.rc
        bash link.sh
        bash time.sh;echo 0 >rc
        ;;
    *) exit 2;;
esac
