# Dynamic native-key transfer witness

Exact Rust 1.100.0 / Edition 2024, safe, dependency-free. This is a new crate
and workload, not a replay of the scalar matrix. Initial source handoff ran
formatting only; compilation/tests/measurement must follow the root's new
source freeze and separate evidence record.

## Contract and representations

Each full `u64` key owns a non-Clone boxed native payload and numeric metadata
with a current row, column and logical word. Payloads are not cloned by the
structure, traversed during bulk actions or moved by relabel/map growth.
The virtual metadata is a word in 64 independent GF(2) lanes. It is not
GF(2^64), and is not a replacement for arbitrary native payload algebra.

The operations are exact native-key lookup, absolute metadata set, insert,
remove, relabel preserving logical value, and compact row feedback

```text
row_delta = bias XOR (mask AND current_column_sum)
```

followed by a row mutation. Each timed operation then performs one key read
(possibly a miss) and one column read. Return status, removed payload ID,
observed payload ID/labels/value, and column value contribute to the checksum.
Insertion rejects a duplicate without changing state and returns the supplied
payload. Removal returns the same Box; the benchmark consumes it, charging
destruction/deallocation within the operation. Missing remove/set/relabel is
a no-op. Fresh insertion compensates for the current row tag, so a new
incarnation does not inherit earlier bulk changes. Row/column domains are
fixed and valid indices are a precondition.

Both implementations use precisely the same deterministic standard-library
`BuildHasherDefault<DefaultHasher>` policy and complete key equality. This
controls hash placement across identical key traces; it is not a randomized
hash-flood defense or a proposed production hash-policy change.

**Ordinary eager row tags** retain logical column sums and per-row BTreeSets
of columns whose actual membership count is odd. A row action updates its
tag and only those affected column sums. It already avoids raw value/payload
traversal and does not scan absent columns.

**Factored current exceptions** use a fixed complete-grid baseline
`H0=ones`, residual column sums `s`, row tags `p`, the scalar
`t=XOR p`, and per-column BTreeSets of parity exceptions `E=H-H0`:

```text
column(h) = s[h] XOR t XOR XOR(p[j] for j in E[h])
```

Insertion/removal toggles one current parity entry; relabel toggles old and
new entries and compensates the residual for changed row tags. The full map
remains authoritative for keys/cardinality/ownership; two records may cancel
in parity while both remain observable. An empty map has `E=ones`, so the
baseline contribution cancels even with nonzero tags. Constructing that empty
representation and then populating a complete grid has real set-allocation
cost, included in setup timing. No baseline reset or sparse/dense switching
occurs. Exception sets encode current membership, never a history log.

## Dense controlled families and their limits

Initialization creates one key per row/column cell, then adds `degree`
extra distinct keys per column at cyclic row offsets. Thus `E` initially has
exactly that column degree. In a square grid, degree one is diagonal `E=I`
of full rank despite one entry per column. Degree equal to the number of
rows makes `E=ones` and the true interaction parity zero; the ordinary eager
control can then skip every column update, while the factored query must
still traverse its exceptions. This is an intentional negative case.

Churn changes the degree. The JSON reports **initial, maximum and final**
exception membership/column degree from an untimed independent replay of the
key labels, measured after complete logical operations. Never interpret the
configured initial degree as a fixed degree throughout a dynamic trace.

Trace mutation probabilities are configured by `POINT_PERCENT` and
`CHURN_PERCENT`, with sum at most 100. A point event assigns an absolute
value. Roughly half of churn inserts/removes from a bounded pool, and the
rest relabels existing keys from at most 64 anchors. All remaining events are
feedback. The pool size is `(rows*columns/16).clamp(32,512)`. These bounded
current sets keep deviation from the initial topology independent of history
length, while allowing arbitrary labels on each insert/relabel. They are a
declared workload restriction, not a claimed general bound for arbitrary
application topology. Exact request counts for all five mutations are
derived outside timing and reported per run. Native-key lookup, set search,
allocation, removal and exception discovery are inside the timed operations.

## Source gates and CLI

After publication of this source, the root may run:

```sh
cargo +1.100.0 test --offline --manifest-path research/issue24-round5/dynamic/Cargo.toml
cargo +1.100.0 clippy --offline --manifest-path research/issue24-round5/dynamic/Cargo.toml --all-targets -- -D warnings
cargo +1.100.0 build --offline --release --manifest-path research/issue24-round5/dynamic/Cargo.toml
```

Four tests cover independent literal-key-map semantics, fully empty map
cancellation and fresh insertion, two-key parity cancellation, and native
address/exact Drop behavior across map growth, relabel, rejection, remove and
reinsert. No older crate tests are part of this validation plan.

```text
nazo-state-issue24-dynamic throughput|latency VARIANT ROWS COLS DEGREE OPS POINT_PERCENT CHURN_PERCENT SEED
```

Variants are `dynamic-eager` and `dynamic-factored`; seed is decimal. Example:

```sh
research/issue24-round5/dynamic/target/release/nazo-state-issue24-dynamic throughput dynamic-factored 64 256 8 16384 20 30 11
```

The independent literal oracle is used in correctness tests. Each timed
invocation uses the source-validated eager representation to compute expected
results outside timing, avoiding an unrelated literal `O(n*ops)` baseline
replay. Both cases use identical inputs/trace. A separate state receives at
most 1024 warmup operations, then a fresh measured state processes the entire
trace. Every final key, label, numeric value, payload ID and column result is
checked. Root's runner should additionally match complete digests across
variants. Throughput and timer-heavy latency are distinct modes.

The expected state, input list and request trace remain allocated during
measurement. Setup includes constructing maps/sets/payloads from an existing
input list; input generation and whole-state destruction are excluded. The
reported map capacity, entry type size, vector capacities and parity-member
counts do not give a full allocation-byte total: BTree node headers/slack,
HashMap control bytes and allocator overhead are unknown. No RSS/PSS, PMU or
allocator census is fabricated. Latency includes clock overhead. All times
are exploratory shared-host evidence until separately admitted hardware.

This witness has sequential Rust borrowing and stable Box payload addresses.
It does not implement concurrent publication, durable commit, TTL or dynamic
growth of the row/column label domain. It transfers the algebra to a real
native-key chain without claiming a complete generic state engine.
