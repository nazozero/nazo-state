#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR H_COMPENSATION_COST LD_PRELOAD
check(){
    local a="$1" f="test-$1/src/byte_memory/usage.rs"
    grep -q '115 passed; 1 failed' "out/$a.log"
    grep -q 'a_full_generation_cannot_be_hidden_by_testing_one_boolean ... FAILED' "out/$a.log"
    grep -A1 'left: 1$' "out/$a.log"|grep -q 'right: 0$'
    python3 - "$a" "$f" <<'PY'
from pathlib import Path
import sys
src=Path(sys.argv[1])/'src/byte_memory/usage.rs'
p=Path(sys.argv[2])
assert p.read_bytes()==src.read_bytes()+Path('proof.rs').read_bytes()
s=p.read_text()
x='        t.split(start);\n        t.adjust(40,1);'
assert s.count(x)==1
# Exercise the original split/fold interleaving using a fresh writer with no
# warm direct hint. Also require the unmodified execution's public result.
i=s.index('    #[test]\n    fn a_full_generation')
j=s.index('    #[test]',i+10)
direct=s[i:j].replace('a_full_generation_cannot_be_hidden_by_testing_one_boolean','warm_primary_still_delivers_the_complete_sum').replace('assert_eq!(sampled.keys,0);','assert_eq!((sampled.keys,sampled.payload_bytes),(1,40));')
s=s[:i]+direct+s[i:].replace(x,'        t.split(start);\n        std::thread::scope(|scope| {scope.spawn(||t.adjust(40,1)).join().unwrap();});')
p.write_text(s)
assert p.read_bytes().startswith(src.read_bytes())
PY
    (cd "test-$a";cargo test --locked -j4 -p nazo-state --lib --test byte_memory --test compact_refill --test ttl -- --test-threads=2)
    python3 -B ../sq6-a/identity.py "$a" |cmp - "out/$a.tree"
}
check hint >out/hint-controls.log 2>&1
check both >out/both-controls.log 2>&1
