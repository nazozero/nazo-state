#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$tools" rev-parse --show-toplevel)
case "$2" in pu5) c=168;; iqu) c=144;; *) exit 2;; esac
cd "$1";mkdir sample29;cd sample29
git -C "$repo" -c core.autocrlf=false archive --format=tar.gz 1a01610c53c45ab8c76f268b78ec954f038e5df5 research/pr158-session-a/resume-20261213/embedded-sampled.rs >driver.tar.gz
cp "$tools"/{run.sh,SCOPE.md} .
bash run.sh "$c"
