#!/usr/bin/env bash
set -euo pipefail
cd /root/h158/emb
export H_CORE=168
test ! -e j2
mkdir -p j2/tcp/bin
cp j1/tcp/{client,run.py,panel2.py} j2/tcp/
for a in base composed directory scope bound; do ln -s "../../../$a/target-builtin/release/nazo-state-server" "j2/tcp/bin/$a";done
ln -s composed j2/tcp/bin/self
for f in directory-release scope-release bound-release more-sessions;do
 while ! grep -q '^ready' "$f.log";do
    if grep -q '^error' "$f.log" || ((SECONDS>2400));then echo "incomplete build $f";exit 1;fi
    sleep 7
 done
done
while ps -C rustc,cargo -o stat= |grep -Eq '^[RDS]'; do sleep 8;done
for a in scope bound;do grep -q '^ready' "$a-tests.log";done
date -u
python3 -B identity.py base composed directory scope bound >j2/release.jsonl
sha256sum bin/sessions-*-builtin bin/commands-{composed,directory,scope,bound}-builtin sessions.rs adriver.rs j2/tcp/client >j2/linked.txt
python3 -B affinity.py >j2/env.txt
python3 -B session_panel.py counters composed,directory,bound,scope,cpuOff 1 >j2/events.jsonl
date -u
python3 -B session_panel.py cpu composed,self,cpuOff,histOff 6 >j2/options.jsonl
date -u
(cd j2/tcp;python3 -B panel2.py composed,self,directory,scope,bound 1 01234567 >../service.jsonl)
date -u
python3 -B session_panel.py short composed,self,directory,scope,bound 6 >j2/short.jsonl
date -u
python3 -B session_panel.py large composed,self,directory,scope,bound 6 >j2/large.jsonl
date -u
sed "s/actual='head-builtin' if arm=='aa'/actual='composed-builtin' if arm=='self'/" arun.py >joint-arun.py
python3 -B joint-arun.py composed-builtin,self,directory-builtin,scope-builtin,bound-builtin commands,request 6 0.5 get,set,mixed20 >j2/api.jsonl
date -u
python3 -B affinity.py >>j2/env.txt
taskset -c 168-175 python3 -B memory_wire.py composed directory bound scope >j2/wire.jsonl
date -u
echo finished
