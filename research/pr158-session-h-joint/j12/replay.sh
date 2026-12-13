#!/bin/bash
# Path to a completed j10/replay.sh pu5 root, including the J11 controls.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$tools" rev-parse --show-toplevel)
cd "$1"
mkdir usage
cd usage
git -C "$repo" -c core.autocrlf=false archive --format=tar.gz 8a6f777ec8c89c9632d41f7483a1a2297e66872e:research/pr158-session-h-embedded driver.rs link.sh run.py >drivers.tar.gz
git -C "$repo" -c core.autocrlf=false archive --format=tar.gz 8270501fec85891d991eefd8d1080b4b47dcc5ff:research/pr158-session-h-joint j8/s8.py j8/watch8.rs j8/pock8.diff j9/p/fold.rs j9/p/install.py j9/p/proof.rs j9/x/new.py j9/z/layout.py j9/z/two-paths.sh >oracle.tar.gz
cp "$tools"/{stage,start,time}.sh .
bash stage.sh
taskset -c 134-191 bash start.sh
