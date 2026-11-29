# Portable verification and evidence boundaries

Read `CONTRACT.md`, `REPORT.zh_CN.md` and `verification/review.md` first.
Use your own checkout of the exact checkpoint in Issue 28. This guide needs
Python 3.10+, Git, a working linker and **Rust 1.100.0 / Edition 2024**.
No third-party Python/Rust dependencies, original researchers' live paths,
benchmark matrices, SAT search, Lean project or network download is needed
after the source and exact toolchain are available.

The generated TSV corpora are temporary. They enumerate exact target record
assignments, including equal-type identity permutations; the Rust program
never serves as its own optimum oracle. The extension and weighted checkers
reuse the same independently written Python target enumerator and are not
three independent implementations of that enumerator.

## 1. Setup

From repository root, in one Bash session:

```bash
set -euo pipefail
RESEARCH_REPO="$(git rev-parse --show-toplevel)"
RESEARCH28="$RESEARCH_REPO/research/issue28-marked-layout"
CHECK28="$(mktemp -d "${TMPDIR:-/tmp}/nazo-issue28.XXXXXX")"
export RESEARCH28 CHECK28
rustc +1.100.0 -Vv > "$CHECK28/rustc.txt"
python3 - <<'PY'
import os, sys
from pathlib import Path
assert sys.version_info >= (3,10)
s=(Path(os.environ['CHECK28'])/'rustc.txt').read_text()
assert 'release: 1.100.0\n' in s
assert 'commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n' in s
print('Exact Rust compiler verified')
PY
```

Use your environment's rustup shim path if `rustc`/`cargo` are not on PATH.
Do not substitute another release or another researcher's private toolchain.
Every run below has a 120-second process budget; timeouts are incomplete work,
not a mathematical rejection. Keep stderr and partial results on failure.

## 2. Parent controls, then independent finite mathematics

```bash
python3 "$RESEARCH_REPO/research/cross-track-audit/sources/verify_marked_graver.py" \
  > "$CHECK28/parent-marked-graver.json"
cmp "$CHECK28/parent-marked-graver.json" "$RESEARCH28/results/parent-marked-graver.json"

timeout 120s python3 "$RESEARCH28/verification/verify_exact_layout.py" \
  --vectors "$CHECK28/issue28-oracle.tsv" --out "$CHECK28/exact-oracle.json"
timeout 120s python3 "$RESEARCH28/verification/verify_extensions.py" \
  --vectors "$CHECK28/issue28-extensions.tsv" --out "$CHECK28/extensions-oracle.json"
timeout 120s python3 "$RESEARCH28/verification/verify_weighted.py" \
  --out "$CHECK28/weighted-oracle.json"
```

Expected totals are 10,937 primary requests, 7,909 extension requests, 29,994
weighted optimum comparisons and 1,298 distinct tested marked vectors.
The parent is same-source replay; the new target oracle is independent from
the Rust algorithm. Primitive checks test complete integer-amplitude ranges.
They establish primitiveness only for the vectors actually checked; no full
Graver basis or stabilization constant is inferred from small enumeration.

## 3. Build and compare native Rust identities

```bash
cd "$RESEARCH28/prototype"
cargo +1.100.0 fmt --check
timeout 120s cargo +1.100.0 build --release --locked --offline
timeout 120s target/release/issue28-marked-layout "$CHECK28/issue28-oracle.tsv" \
  > "$CHECK28/rust-primary-final.json"
timeout 120s target/release/issue28-marked-layout "$CHECK28/issue28-extensions.tsv" \
  > "$CHECK28/rust-extensions.json"
```

The program asserts every admission and optimum, exact requested new class,
unchanged other classes, complete keys, stable native payload addresses,
exactly-once destruction and index invariants. It also checks sustained
named transitions, the q=1..8 sharp family and N scaling operation counts.
There are no timing or concurrency claims. Observed Work maxima count
accepted requests; rejected requests do not expose Work through this API.

## 4. Compare receipts and their hashes

```bash
python3 - <<'PY'
import hashlib, json, os
from pathlib import Path
r=Path(os.environ['RESEARCH28'])
o=Path(os.environ['CHECK28'])
for name in ['exact-oracle.json','extensions-oracle.json','weighted-oracle.json']:
    current=json.loads((o/name).read_text())
    saved=json.loads((r/'results'/name).read_text())
    assert current == saved, name
for name in ['rust-primary-final.json','rust-extensions.json']:
    current=json.loads((o/name).read_text())
    saved=json.loads((r/'results'/name).read_text())
    # Allocated buffer bytes can differ on another pointer-width target.
    # The recorded run is x86_64. Require identical receipts on that host
    # model; otherwise review these explicit byte fields separately.
    assert current == saved, name
for name in ['issue28-oracle.tsv','issue28-extensions.tsv']:
    print(name, hashlib.sha256((o/name).read_bytes()).hexdigest())
print('All retained receipts agree')
PY
```

`results/final-manifest.json` binds the final source and retained receipts.
`results/primary-manifest.json` is an intentionally historical binding to
the pre-optimization source at `fb91722e5eded8e4c647ce591e43e93c767960fc`;
read that Git object when reproducing the earlier 13-vs-16 bucket-read change.
It does not claim its old source hash matches the later optimized file.

The current results are proofs reviewed by this research team plus exact
finite and sequential implementation evidence. They do not establish Rust
weak-memory publication, multiwriter isolation, FnOnce panic staging, TTL,
crash recovery, physical latency/throughput superiority, or external
proof-assistant certification. Those are explicitly unperformed later gates.
