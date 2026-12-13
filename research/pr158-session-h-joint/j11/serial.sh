#!/bin/bash
set -eu
while ! test -s build.rc;do sleep 10;done
test "$(cat build.rc)" = 0
bash arm.sh && echo 0 >checked || { echo 1 >checked;exit 1; }
bash timings.sh positions service short large long && echo 0 >timed || { echo 1 >timed;exit 1; }
