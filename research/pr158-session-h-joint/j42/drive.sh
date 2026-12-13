#!/bin/bash
set -euo pipefail
test "$(cat ../hint41/drive.rc)" = 0
bash build.sh >build.log 2>&1
echo 0 >build.rc
bash link.sh
bash time.sh
