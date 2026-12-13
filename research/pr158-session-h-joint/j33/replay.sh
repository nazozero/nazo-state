#!/bin/bash
# From a full git clone. Reuse J10 and J29 as specified in ../j10/REPLAY.md.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$tools" rev-parse --show-toplevel)
old=e7113e8e0fff408132b3a7f42cb4c810bd3e5b3b
origin=6e3e7b702e1b67314ed31a56c7298ca3f620c8f1
pr=3484d69a4bc2d53e0fdf56dbe58892ff040b7309
candidate=f20c5f22abab758d79b6aead379c1376802a3ffa
git -C "$repo" diff --exit-code "$origin" "$pr" -- src crates Cargo.toml Cargo.lock rust-toolchain.toml
test "$(git -C "$repo" rev-parse "$candidate^")" = "$pr"
case "$2" in iqu|pu5) ;; *) exit 2;; esac
cd "$1"
case "$3" in
    anchor)
        mkdir joint33; cd joint33
        cp "$tools"/anchor.sh .
        mapfile -t files < <(git -C "$repo" diff --name-only --diff-filter=AM "$old" "$origin" -- src crates Cargo.toml Cargo.lock rust-toolchain.toml tests examples tools README.md)
        test "${#files[@]}" = 11
        git -C "$repo" archive --format=tar.gz "$origin" -- "${files[@]}" >anchor.tar.gz
        bash anchor.sh ;;
    local)
        cd joint33
        cp "$tools"/{link.sh,vary.py,wire.py,gate.sh,time.sh,capacity.py,plan.py,guard.sh,build.sh,levels.rs,SCOPE.md,prepare.sh} .
        mapfile -t files < <(git -C "$repo" diff --name-only "$pr" "$candidate" -- src crates tests)
        test "${#files[@]}" = 11
        git -C "$repo" archive --format=tar.gz "$candidate" -- "${files[@]}" >local.tar.gz
        printf 'local %s %s %s\n' $(git -C "$repo" rev-parse "$candidate:src" "$candidate:crates" "$candidate:Cargo.lock") >expected.tree
        bash prepare.sh
        bash guard.sh
        bash build.sh
        bash link.sh
        bash gate.sh
        bash time.sh "$2"
        echo 0 >rc ;;
    *) exit 2 ;;
esac
