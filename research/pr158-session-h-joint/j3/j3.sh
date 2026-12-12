#!/usr/bin/env bash
set -euo pipefail
cd /root/h158/emb
export H_CORE=168
test ! -e j3/service.jsonl
mkdir -p j3/tcp/bin
cp j1/tcp/{client,run.py,panel2.py} j3/tcp/
for a in composed flat tickA paired bank lazylog;do ln -sf "../../../$a/target-builtin/release/nazo-state-server" "j3/tcp/bin/$a";done
ln -sf composed j3/tcp/bin/self
for f in flat-resume tickA-resume paired-resume bank-work lazylog-work;do
 while ! grep -q '^ready' "$f.log";do
    if grep -q '^error' "$f.log" || ((SECONDS>3000));then echo "incomplete build $f";exit 1;fi
    sleep 8
 done
done
while ps -C rustc,cargo -o stat= |grep -Eq '^[RDS]'; do sleep 5;done
date -u
python3 -B identity.py composed directory flat tickA paired bank lazylog >j3/release.jsonl
sha256sum bin/{sessions,commands}-{composed,directory,flat,tickA,paired,bank,lazylog}-builtin sessions.rs adriver.rs j3/tcp/client >j3/linked.txt
for f in bin/{sessions,commands}-{composed,directory,flat,tickA,paired,bank,lazylog}-builtin;do echo "$f";readelf -n "$f"|grep 'Build ID';done >j3/buildids.txt
for x in flat tickA paired bank lazylog;do
 echo "$x";f="$x-tests.log"
 if [ -e "$x-tests-resumed.log" ];then head -2 "$f";f="$x-tests-resumed.log";fi
 grep 'tests done' "$f"
 grep 'test result:' "$f"
done >j3/tests.txt
taskset -c 168-175 python3 -B observe_wire.py composed flat tickA paired bank lazylog >j3/oracle.jsonl
taskset -c 168-175 python3 -B memory_wire.py composed flat tickA paired bank lazylog >j3/wire.jsonl
python3 -B affinity.py >j3/env.txt
python3 -B session_panel.py counters composed,flat,directory,tickA,paired,bank,lazylog 1 >j3/events.jsonl
date -u
(cd j3/tcp;python3 -B panel2.py composed,self,flat,tickA,paired,bank,lazylog 1 01234567 >../service.jsonl)
date -u
python3 -B session_panel.py short composed,self,flat,tickA,paired,bank,lazylog,directory 6 >j3/short.jsonl
date -u
python3 -B session_panel.py large composed,self,flat,tickA,directory 6 >j3/large.jsonl
date -u
python3 -B joint-arun.py composed-builtin,self,flat-builtin,tickA-builtin,paired-builtin,bank-builtin,lazylog-builtin commands,request 6 0.5 get,set,mixed20 >j3/api.jsonl
python3 -B affinity.py >>j3/env.txt
date -u
echo finished
