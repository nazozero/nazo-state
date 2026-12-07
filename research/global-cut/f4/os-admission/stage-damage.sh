#!/bin/sh
# Corrupt the first unflushed stage record after true process death. Private fixture only.
set -eu
bin=$1
scratch=$2
d=$(mktemp -d "$scratch/os-damage-XXXXXX")
trap 'rm -rf "$d"' EXIT
"$bin" stage "$d/live" kill 4 64 2048 0 > "$d/ready" &
pid=$!
while ! grep -qx ACK "$d/ready"; do kill -0 "$pid"; sleep .005; done
kill -9 "$pid"
wait "$pid" || test "$?" -eq 137
stage="$d/live/shard-0.stage"
word() { od -An -tu8 -j "$1" -N 8 "$stage" | tr -d ' '; }
cap=$(word 8)
committed=$(word 16)
selector=$(word 24)
drained=$(word $((32 + (selector % 2) * 24 + 16)))
test "$committed" -gt "$drained"
off=$((4096 + drained % cap + 4))
byte=$(od -An -tu1 -j "$off" -N 1 "$stage")
printf "\\$(printf '%03o' $((byte ^ 1)))" | dd of="$stage" bs=1 seek="$off" conv=notrunc status=none
first=0; "$bin" stage "$d/live" open 4 64 2048 0 > "$d/first" 2>&1 || first=$?
second=0; "$bin" stage "$d/live" open 4 64 2048 0 > "$d/second" 2>&1 || second=$?
values=0; "$bin" stage "$d/live" verify 4 64 2048 0 > "$d/verify" 2>&1 || values=$?
printf 'committed=%s drained=%s flipped_offset=%s first_open_status=%s second_open_status=%s value_oracle_status=%s\n' "$committed" "$drained" "$off" "$first" "$second" "$values"
head -c 350 "$d/first"; echo
test "$first" -ne 0 && test "$second" -eq 0 && test "$values" -ne 0
