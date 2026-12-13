#!/bin/bash
set -euo pipefail
# Print only the relevant instructions from the actual Linux native clients.
for a in anchor local base;do
    path=../joint33/bin/$a/embedded-native
    read -r s z _ name < <(nm -CS "$path"|grep '::lock_snapshot_shards$')
    echo "$a $s $z"
    objdump -d -Mintel --start-address=0x"$s" --stop-address=$((16#$s+16#$z)) "$path" |
    awk -F '\t' '{if ($3 ~ /^movdqa.*XMMWORD.*xmm0/) print $3; if ($3 ~ /^(lea|shl|imul|lock cmpxchg) /) {print $3; if ($3 ~ /^lock/) seen=1} if(seen){exit}}' || test "$?" = 141
done
