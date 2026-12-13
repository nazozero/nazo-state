#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
# After J11, with no measurement running.
mkdir clocks
cd clocks
cp "$tools"/{trace.py,frames.rs,stacks.sh} .
bash stacks.sh
cp events.jsonl paths.jsonl
sha256sum paths.jsonl >>trace.id
