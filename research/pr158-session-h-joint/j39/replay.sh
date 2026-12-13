#!/bin/bash
# Pass an existing J33/J27/J25 CNB iqu workspace and an exact Git checkout containing the PR refs.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$2" && pwd)
cd "$1"
mkdir load39
cd load39
cp "$tools"/{SCOPE.md,PLAN.md,anchor.sh,args.py,profile.sh,start.sh,count.sh,instrument.py,count.py,measure.py,recount.sh,guard.sh,rotate.py,cases.py,link.sh,time.sh} .
pr=a5f8038553784ae8402971987a9822de40fb2562
mapfile -t changes < <(git -C "$repo" diff --name-only 3484d69a "$pr" -- src crates Cargo.lock Cargo.toml rust-toolchain.toml)
test "${#changes[@]}" = 2
git -C "$repo" archive --format=tar.gz -o "$PWD/delta.tar.gz" "$pr" -- "${changes[@]}"
bash anchor.sh
echo 0 >anchor.rc
bash profile.sh
echo 0 >profile.rc
bash start.sh first
echo 0 >first.rc
bash guard.sh first
echo 0 >guard.rc
# Preserve the deliberately reproduced failed linearity assumption. Its first record is checked.
if bash count.sh >meter.log 2>&1;then exit 1;else echo $? >meter.rc;fi
grep -q '^AssertionError' meter.log
bash recount.sh
bash link.sh
bash time.sh
echo 0 >rc
