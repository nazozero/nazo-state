#!/bin/bash
set -eu
# Execute on iqu after stage.sh. The affinity substitutions are idempotent.
sed -i 's/{168,170,172,174}/{144,145,146,147}/g;s/{176,177,178,179}/{143,148,149,150}/g;s/\x27cpu168\x27,\x27cpu170\x27,\x27cpu172\x27,\x27cpu174\x27/\x27cpu144\x27,\x27cpu145\x27,\x27cpu146\x27,\x27cpu147\x27/g' tcp/run.py
sed -i 's/{176}/{150}/g' session_panel.py
sed -e '/^test .*cat gated/d;/^for name in carry local/d;/last-verb-check/d' \
    -e 's/read catalog local carry joined/read carry joined/g;s/read catalog carry local joined/read carry joined/g;s/anchor catalog read joined/anchor read joined/g;s/anchor,carry,local,joined,catalog,read/anchor,carry,joined,read/g' \
    -e 's/168-191/143-150/g;s/{168}/{144}/g;s/{176}/{150}/g;s/len(d)==48/len(d)==32/' \
    -e '/^sed .*counter_wire\.py/a sed -i "s/{168,170,172,174}/{144,145,146,147}/;s/{176,177,178,179}/{143,148,149,150}/" counter.py' \
    check.sh >check-i.sh
sed -e 's/,carry,local,read,joined,catalog/,carry,read,joined/g;s/carry joined catalog/carry joined/g' measure.sh >measure-i.sh
test "$(grep -c '\[143,144,146,148\]' sessions.rs)" = 1
grep 'affinity' tcp/run.py session_panel.py
while ! test -s built;do sleep 10;done
test "$(cat built)" = 0
bash check-i.sh && echo 0 >checked || { echo 1 >checked;exit 1; }
bash measure-i.sh short long service large && echo 0 >timed || { echo 1 >timed;exit 1; }
