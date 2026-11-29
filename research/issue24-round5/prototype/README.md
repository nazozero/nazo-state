# Dense action witnesses and measurement contract

Source-only status before the parent publishes and runs the new checkpoint.
Exact Rust 1.100.0, Edition 2024, dependency-free, safe Rust. This crate has
not run its tests or measurements at initial handoff. `cargo fmt` was run.
It does not modify the predecessor crate or replay historical experiments.

## Crossing partitions

There are `a × b × c` fixed scalar coordinates. All supplied initial words
may be arbitrary and dense. Row tags are `p`; residual column XORs are `s`.
For odd `c`, a logical column is `s_k XOR t`, with `t=XOR_j p_j`. For even
`c` the correction is zero and is not maintained. The prototype implements
64 independent GF(2) lanes using XOR/AND, not the field GF(2^64).

The compact action `(j,k,mask,bias)` changes every logical word in row `j`
by `bias XOR (mask AND current_column(k))`. Biases are independent random
input, so a long feedback-only trace is not designed to collapse to zero.
Arbitrary point XOR, absolute point set, raw reads and column reads are exact.
A two-action batch reads both source columns before applying either delta;
that is snapshot batch semantics in one sequential process. No concurrent
atomic-publication, durability or native-borrow claim is made.

| Variant | Representation | Elementary row action |
| --- | --- | --- |
| `grid-direct` | Physical logical values and exact cached column sums | `b*c` raw changes, plus `b` summary changes for odd `c` |
| `grid-eager` | Ordinary row lazy tags and exact cached column sums | One tag change, plus `b` summary changes for odd `c` |
| `grid-scan` | Row lazy tags; no cached column summaries | One tag change; requested source column actually scans `a*c` residual words and applicable tags |
| `grid-factored` | Row lazy tags, residual columns and one image scalar | One tag change and, for odd `c`, one image change |

The strongest simple grid control is eager row tags. Direct materialization
already caches columns; it is not penalized by rescanning them. Even `c` is
an intentional control where the eager implementation also skips all column
changes. Every grid timed operation contains its mutation, one raw scalar
read and one exact column scalar read. One seventh of eligible feedback
positions uses a two-action batch; this ratio follows the fixed trace and
does not depend on the representation.

## Full coimage with systematic access

For even `n`, the second family uses `u=ones` and `v_j=ones+e_j` over GF(2).
A compact feedback action adds the same
`bias XOR (mask AND (XOR_all(x) XOR x_j))` to every word. The vectors `v_j`
have rank `n`, yet `GlobalLazy` needs one residual XOR sum and one selected
raw residual read, together with one global tag. Dense residuals remain
fully stored. Arbitrary point XOR/set remain supported.

| Variant | Purpose |
| --- | --- |
| `coimage-direct` | Physical values plus global XOR sum; bulk mutates all words |
| `coimage-lazy` | Ordinary global lazy tag plus residual sum; this is also the action-lift implementation |
| `coimage-eager` | Explicitly maintain all `n` derivative values; point XOR updates `n-1` derivatives |

The eager coimage variant isolates the cost of materializing every derivative;
it is not a claim about the best conventional algorithm. The best simple
global-lazy method and this factored witness coincide. **There is no separate
performance or novelty claim over that method.** The theoretical purpose is
to refute equating full coimage rank with a requirement to maintain `n` extra
summaries when charged raw-coordinate reads are permitted.

One coimage timed operation contains a point XOR, point set or compact
feedback action, followed by one raw read. It is a different unit from the
grid operation and from the predecessor cyclic-product operation.

## Validation and CLI

After a source checkpoint is published, run:

```sh
cargo +1.100.0 test --manifest-path research/issue24-round5/prototype/Cargo.toml
cargo +1.100.0 clippy --manifest-path research/issue24-round5/prototype/Cargo.toml --all-targets -- -D warnings
cargo +1.100.0 build --release --manifest-path research/issue24-round5/prototype/Cargo.toml
```

Six source tests cover dense mixed traces and two-action snapshots, tiny
binary states, arbitrary point sets, odd/even intersection feedback, singular
actions and an independent full-array oracle for each family. They are new
checks of this crate; no historical test is counted as new evidence.

Executable syntax:

```text
nazo-state-issue24-actions throughput|latency VARIANT ROWS COLS REPLICAS OPS POINT_PERCENT SEED
```

For coimage cases, `n=ROWS*COLS*REPLICAS` must be even; the grid shape is only
a way to specify its size. `SEED` is an unsigned decimal integer. Examples:

```sh
research/issue24-round5/prototype/target/release/nazo-state-issue24-actions throughput grid-factored 32 256 1 16384 20 1
research/issue24-round5/prototype/target/release/nazo-state-issue24-actions throughput grid-eager 32 256 1 16384 20 1
research/issue24-round5/prototype/target/release/nazo-state-issue24-actions latency coimage-lazy 1 4096 1 4096 50 1
```

Each invocation constructs the same dense inputs and trace for matched cases,
computes a complete direct-control expected digest outside timing, warms a
separate fresh candidate with the first `min(1024,OPS)` operations, and times
a new candidate on the complete trace. Every returned scalar enters the
checksum. After timing every raw scalar is compared with the direct final
state, and all grid column results are checked. The expected control remains
allocated during the timed pass; its footprint is not included in the
candidate's reported retained capacity. No outlier rejection occurs.

Throughput and per-operation latency are separate modes. Latency samples
include `Instant` overhead and are aggregated to nearest-rank quantiles; the
raw latency vector is not printed. Its preallocated sample buffer and the
request trace are outside the candidate retained-capacity count. Reported
setup time measures candidate construction from an already allocated input,
not input parsing/allocation or full destruction. Trace timing excludes
construction, verification and destruction. Vector capacities plus the
compiled struct size are retained representation bytes, not RSS or traffic.

There is no timed heap allocation in the source operation paths, but no
allocator census is performed: allocator counts remain null. CPU cycles,
instructions, misses and physical isolation are also unverified/null.
Pin and freeze source/compiler/binary in the parent runner; preserve all runs
and present these only as exploratory shared-host measurements. This
follow-up changes the semantic workload from cyclic convolution to declared
dense feedback actions; it must not be reported as a fix measured against
the old convolution timings or a general state-engine win.

## Unimplemented boundaries

This crate does not yet implement dynamic basis charts, dynamic topology,
query-family expansion, arbitrary bilinear coefficient queries, native
object lifetimes, exact TTL expiration, concurrent transactions or durable
state. Such extensions must pay their own input, information and publication
costs. No sparse/dense switching rule appears in this prototype.
