#!/bin/bash
set -euo pipefail
test "$(cat compile.rc)" = 0
bash link.sh
bash time.sh "$1"
