#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$tools" rev-parse --show-toplevel)
cd "$1"
mkdir survey
cd survey
git -C "$repo" cat-file blob 18ac31ce42226e04e32a0f32d15d85aecbcce5af:research/pr158-session-h/sample.rs >sample.rs
cp "$tools"/{survey.py,run.sh} .
bash run.sh
