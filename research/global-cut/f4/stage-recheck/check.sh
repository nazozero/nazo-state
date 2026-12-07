#!/bin/sh
set -eu
orig=$1
strict=$2
scratch=$3
d=$(mktemp -d "$scratch/stage-recheck-XXXXXXXX")
trap 'rm -rf "$d"' EXIT

seed() {
  live=$1
  size=$2
  ready="$d/ack"
  : > "$ready"
  "$orig" stage "$live" kill 4 "$size" 2048 0 > "$ready" &
  pid=$!
  for i in $(seq 1 2000); do
    grep -qx ACK "$ready" && break
    kill -0 "$pid"; sleep .005
  done
  grep -qx ACK "$ready"
  kill -9 "$pid"
  wait "$pid" || test "$?" -eq 137
}

for size in 64 4096; do
  live="$d/clean-$size"
  seed "$live" "$size"
  "$strict" stage "$live" verify 4 "$size" 2048 0
  "$strict" stage "$live" verify 4 "$size" 2048 0
  printf 'healthy-kill bytes=%d acked=8192 keys=256 verified_twice=yes\n' "$size"
done

seed "$d/seed" 64
for case in first-crc second-crc header lineage last-shard; do
  live="$d/$case"
  cp -r "$d/seed" "$live"
  id=0
  if test "$case" = last-shard; then id=7; fi
  stage="$live/shard-$id.stage"
  aof="$live/shard-$id.aof"
  cp "$stage" "$d/backup"
  u64() { od -An -tu8 -j "$1" -N 8 "$stage" | tr -d ' '; }
  cap=$(u64 8); selector=$(u64 24); slot=$((32+(selector%2)*24))
  committed=$(u64 16); drained=$(u64 $((slot+16)))
  test "$committed" -gt "$drained"
  first=$((4096 + drained % cap))
  case "$case" in
    first-crc|last-shard) off=$((first+4)); want="torn committed stage" ;;
    second-crc) n=$(od -An -tu4 -j "$first" -N 4 "$stage"); off=$((first+8+n+4)); want="torn committed stage" ;;
    header) off=0; want="invalid existing stage header" ;;
    lineage) off=$slot; want="another log" ;;
  esac
  byte=$(od -An -tu1 -j "$off" -N 1 "$stage")
  printf "\\$(printf '%03o' $((byte ^ 1)))" | dd of="$stage" bs=1 seek="$off" conv=notrunc status=none
  before=$(sha256sum "$aof" "$stage")
  for attempt in 1 2; do
    status=0
    "$strict" stage "$live" open 4 64 2048 0 > "$d/error" 2>&1 || status=$?
    test "$status" -ne 0
    grep -Fq "$want" "$d/error"
    test "$(sha256sum "$aof" "$stage")" = "$before"
  done
  cp "$d/backup" "$stage"
  "$strict" stage "$live" verify 4 64 2048 0
  "$strict" stage "$live" verify 4 64 2048 0
  printf 'damage=%s shard=%d statuses=reject,reject originals_unchanged=yes restore_original_stage=verified_twice\n' "$case" "$id"
done

for variant in old fixed; do
  if test "$variant" = old; then bin="$orig"; else bin="$strict"; fi
  vals=$("$bin" stage "$d/count-$variant" run 1 64 32768 0)
  set -- $vals
  test "$1" = 32768
  test "$7" = 8
  printf 'healthy-small variant=%s operations=%s writes_including_final_barrier=%s write_bytes=%s\n' "$variant" "$1" "$7" "$8"
done
