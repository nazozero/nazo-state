#!/bin/bash
set -euo pipefail
test "$(cat qualified)" = 0
test -x bin/sessions-pull-builtin
test ! -e out/read
mkdir -p out/read tcp/bin
ln -s ../sq6-r1/leaf leaf
ln -s ../sq6-l/lru lru
ln -s ../../sq6-l/bin/sessions-lru-builtin bin/sessions-lru-builtin
for a in leaf pull lru;do
  ln -s "../../$a/target-builtin/release/nazo-state-server" "tcp/bin/$a"
done
ln -s leaf tcp/bin/self
ln -s ../../sq6-r1/bin/sessions-leaf-builtin bin/sessions-leaf-builtin
cp ../sq6-r1/tcp/{run.py,client,panel2.py} tcp/
cp ../sq6-r1/panel.py .
sed "s/src='hbase'/src='leaf'/" counter_wire.py >r9.py
sed "s/binary='fixed'/binary='leaf'/" ../sq6-r1/session_panel.py >sp9.py
sha256sum tcp/bin/{leaf,pull,lru,self} bin/sessions-{leaf,pull,lru}-builtin tcp/{run.py,client} >out/read/elf
d=out/read
python3 -B sections.py leaf pull >"$d/sections.jsonl"
python3 -B observe_wire.py pull lru >"$d/wire.jsonl"
python3 -B r9.py check leaf pull >"$d/toggle.jsonl"
