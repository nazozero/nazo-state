#!/bin/bash
# Run after J33. J27/libsample is needed only for the iqu path.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
test "$(cat joint33/timed)" = 0
mkdir hold35
cd hold35
cp "$tools"/{SCOPE.md,RELEASE.md,profile.sh,count.sh,instrument.py,count.py,build.sh,change.py,guard.sh,extra.rs,schedule.py,link.sh,time.sh} .
if test "$2" = iqu; then
   bash profile.sh
   bash count.sh local
   python3 -B count.py local >out/count-local.jsonl
elif test "$2" = pu5; then
   mkdir out
   cp ../joint33/out/{anchor,local,base}.{tree,id} out/
else
   exit 2
fi
bash build.sh
echo 0 >release.rc
if test "$2" = iqu; then
   bash count.sh reuse
   python3 -B count.py reuse >out/count-reuse.jsonl
fi
bash guard.sh
echo 0 >verify.rc
bash link.sh
bash time.sh "$2"

echo 0 >rc
