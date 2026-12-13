#!/usr/bin/env bash
# In a fresh export dir. No SSH. Supply verified CPU lists, e.g. two disjoint csv sets.
set -euo pipefail
test ! -e tcp
sha256sum --quiet -c SHA256SUMS
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
mkdir tcp tcp/bin bin out
python3 -B affinity.py "$1" "$2" >out/affinity.jsonl
{ date -u; uname -mrs; rustc -Vv; cargo -V; cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us /sys/fs/cgroup/cpu/cpu.cfs_period_us /sys/fs/cgroup/memory/memory.limit_in_bytes; lscpu|sed -n '1,24p'; } >out/env.txt
cp panel2.py run.py tcp/
rustc --edition 2024 -O client.rs -o tcp/client
# Select names fixed before starting, not by the results.
for a in head leaf prior fixed base;do
    ar="$a"
    if [[ "$a" = leaf ]];then ar=head;fi
    mkdir "$a"
    tar -xf "$ar.tar.gz" -C "$a"
    if [[ "$a" = leaf ]];then
        (cd leaf && git -c core.autocrlf=false apply --check ../control.diff && git -c core.autocrlf=false apply ../control.diff)
        test "$(git hash-object --no-filters leaf/src/byte_memory/access.rs)" = 5371284be68f0c96de430ce7c4c087b4638ba565
        test "$(git hash-object --no-filters leaf/crates/nazo-state-server/src/diagnostics.rs)" = d83250467b01c118951af36dcd65cc4babfe594f
        test "$(git hash-object --no-filters leaf/crates/nazo-state-server/src/client.rs)" = 3517e82353ff0378c4f057f7fa791b188890b207
        test "$(git hash-object --no-filters leaf/crates/nazo-state-server/src/client/clock_tests.rs)" = 2a320055f383251d9e211bf410ef9600c6e901fd
        test "$(git hash-object --no-filters leaf/crates/nazo-state-server/src/embedded.rs)" = 52bc3c7d5985e0e1537f568d58a724c75458b0d5
    fi
    (cd "$a"; CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --release --locked -j6 -p nazo-state-server >../out/build-"$a".log 2>&1)
    ln -s "../../$a/target-builtin/release/nazo-state-server" "tcp/bin/$a"
    { sha256sum "$a/Cargo.lock" "tcp/bin/$a"; readelf -n "tcp/bin/$a" |grep 'Build ID' || echo 'build-id absent'; } >>out/elf
    if [[ $a != base ]];then bash sessions_link.sh "$a" builtin commands >>out/elf;fi
done
ln -s fixed tcp/bin/self
sha256sum tcp/bin/* tcp/client bin/* >>out/elf
taskset -c "$2" python3 -B observe_wire.py head leaf prior fixed >out/oracle.jsonl
# Functional controls must pass before any timing.
tcp=fixed,self,base,head,leaf,prior
emb=fixed,self,head,leaf,prior
for f in cpu/cpu.stat memory/memory.usage_in_bytes;do cat "/sys/fs/cgroup/$f" >>out/before.txt;done
(cd tcp; python3 -B panel2.py "$tcp" 1 01234567) >out/service.jsonl
python3 -B report.py out "$tcp" 01234567 1
python3 -B session_panel.py short "$emb" 6 >out/short.jsonl
python3 -B session_panel.py large "$emb" 6 >out/large.jsonl
python3 -B panel.py out "$emb" short large
python3 -B slowbench.py tcp "$emb" full >out/slow.jsonl
python3 -B slowreport.py out "$emb"
python3 -B contrast.py out service,short,large,slow self/fixed,fixed/base,fixed/head,fixed/prior,leaf/head,leaf/base,head/base cross.csv
for f in cpu/cpu.stat memory/memory.usage_in_bytes;do cat "/sys/fs/cgroup/$f" >>out/after.txt;done
wc -l out/*.jsonl
date -u
