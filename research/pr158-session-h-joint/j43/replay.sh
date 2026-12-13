#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$2" && pwd)
cd "$1"
mkdir acct43;cd acct43
cp "$tools"/{SCOPE.md,change.py,limits.rs,anchor.sh,build.sh,traits.sh,guard.sh,link.sh,cases.py,churn.py,rotate.py,time.sh,layout.rs,layout.sh} .
pr=a5f8038553784ae8402971987a9822de40fb2562
mapfile -t changes < <(git -C "$repo" diff --name-only 3484d69a "$pr" -- src crates Cargo.lock Cargo.toml rust-toolchain.toml)
test "${#changes[@]}" = 2
git -C "$repo" archive --format=tar.gz -o "$PWD/delta.tar.gz" "$pr" -- "${changes[@]}"
bash anchor.sh;echo 0 >anchor.rc
bash build.sh;echo 0 >build.rc
bash guard.sh bound;echo 0 >guard.rc
bash layout.sh;echo 0 >layouts.rc
bash link.sh
bash time.sh
echo 0 >rc
