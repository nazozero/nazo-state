#!/bin/bash
# Use a J10 base/anchor host root. Source for the eight Native cells is A's driver.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$tools" rev-parse --show-toplevel)
case "$2" in pu5) c=168;; iqu) c=144;; *) exit 2;; esac
cd "$1";mkdir acc28;cd acc28
git -C "$repo" -c core.autocrlf=false archive --format=tar.gz 1a01610c53c45ab8c76f268b78ec954f038e5df5 tools/research/pr158_a_resume/embedded.rs research/pr158-session-a/resume2-20261213/view-measure.py >a.tar.gz
git -C "$repo" -c core.autocrlf=false archive --format=tar.gz 8270501fec85891d991eefd8d1080b4b47dcc5ff:research/pr158-session-h-joint j8/s8.py j8/watch8.rs j8/pock8.diff j9/p/proof.rs >common.tar.gz
git -C "$repo" -c core.autocrlf=false archive --format=tar.gz 8a6f777ec8c89c9632d41f7483a1a2297e66872e:research/pr158-session-h-embedded driver.rs link.sh run.py >drivers.tar.gz
cp "$tools"/{prepare.sh,build.sh,change.py,SCOPE.md,control.py,edge.rs,guard.sh,time.sh,cases.py} .
bash prepare.sh
bash guard.sh
bash build.sh
bash time.sh "$c"
