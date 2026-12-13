#!/bin/bash
# Run in the fold directory after time.sh. Only test copies are instrumented.
set -euo pipefail
test "$(cat timed)" = 0
test ! -e interleave
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
export CARGO_TARGET_DIR=$PWD/interleave/target
mkdir interleave
for arm in joint split;do
    python3 -B identity.py "$arm" |cmp - out/"$arm".tree
    dest=interleave/$arm
    mkdir "$dest"
    tar -C "$arm" --exclude='target*' -cf - .|tar -C "$dest" -xf -
    python3 -B - "$dest" <<'PY'
from pathlib import Path
import sys
d=Path(sys.argv[1])
p=d/'crates/nazo-state-server/src/diagnostics.rs'
s=p.read_text()
hook='                c.nanos.store(0, Relaxed);'
assert s.count(hook)==1
s=s.replace(hook,'''                #[cfg(test)]
                if c.nanos.load(Relaxed) == 3400 {
                    let observed = std::thread::scope(|scope| scope.spawn(|| checkpoint_calls(self)).join().unwrap());
                    eprintln!("during={observed}");
                    assert_eq!(observed, EXPECTED);
                }
'''.replace('EXPECTED', '1' if d.name=='split' else '0')+hook)
s+='''
#[cfg(test)]
fn checkpoint_calls(s: &Stats) -> u64 {
    s.info(false, false, true).lines()
        .find_map(|line| line.strip_prefix("total_commands_processed:"))
        .unwrap().parse().unwrap()
}
#[test]
fn two_completed_gets_during_reset() {
    let s = Stats::default();
    s.configure(Options { tracking: true, slow_us: -1, ..Options::default() });
    let client = Record::new(1);
    let args = Args::from_spans(b"GETk", &[(0,3),(3,4)]);
    for n in [500, 2900] {
        s.record(&client, args, Duration::from_nanos(n), b"+OK\\r\\n", 0, true, None, 0);
    }
    assert_eq!(checkpoint_calls(&s), 2);
    eprintln!("before=2");
    s.reset();
    assert_eq!(checkpoint_calls(&s), 0);
    eprintln!("after=0");
}
'''
p.write_text(s)
PY
    python3 -B identity.py "$dest"
    echo "$arm"
    (cd "$dest";cargo test --locked -j6 -p nazo-state-server --lib --message-format=json --no-run) >interleave/"$arm".jsonl
    exe=$(python3 -B -c 'import json,sys; exe=[j["executable"] for j in map(json.loads,sys.stdin) if j.get("executable") and j["target"]["kind"]==["lib"]];assert len(exe)==1;print(exe[0])' <interleave/"$arm".jsonl)
    sha256sum "$exe"
    readelf -n "$exe" |grep 'Build ID'
    "$exe" --exact diagnostics::two_completed_gets_during_reset --nocapture --test-threads=1 >interleave/"$arm".txt 2>&1
    grep -q '1 passed' interleave/"$arm".txt
    grep -q 'during=' interleave/"$arm".txt
    cat interleave/"$arm".txt
done
echo VERIFIED
