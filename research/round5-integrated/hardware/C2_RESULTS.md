# C2 native discriminator: independent hardware reading

## Outcome and exact evidence

The pair witness does not pass the sparse-expiry performance discriminator. At
65,536 keys, its median full expiry cycle costs 30,434 ns, versus 10,924 ns for
the same pair layout with a cached minimum. The route-only cached control costs
10,919 ns and Baseline costs 27,595 ns. The pair's smaller explicit summary
storage therefore does not establish lower execution cost. This negative result
supports testing one selected owner and a compact explicit selector before
adopting any representation.

This review derives from the root's **96 retained C2 runs**, not a rerun:

- Source checkpoint: `1c6d5bbc66a0bb1482bedf519e1158a3abc4f5b5`.
- Actual optimized executable SHA-256:
  `8fa8d0ec035ce57a223696575ba3799b871d2441d2f8244b407a7bbcd43e5c61`.
- Complete raw-row SHA-256:
  `46d9f22d15b84575577f9d94c6f8a1fe15b9370d8b0dd67cb9eab55a28f8a468`.
- `results/c2-internal/manifest.json` binds all measured source files and the
  invocation order; `verification.json` records unchanged sources and binary.
- `independent-validation.json` independently checks exit status, per-row binary
  bindings, throughput mode, and equal operation/checksum results across all
  four contenders in each of 24 workload/size/repetition groups.
- `codegen-c2-internal.json` inspects the actual C2 executable before replacement:
  the no-operation-timer loop calls the real sparse-expiry closure and consumes
  its result. The emitted pair path loads two owner pointers and their deadline
  fields; the cached path reads the indexed scalar deadline representation.

`independent-summary.csv` and `.json` preserve exact derived values. No run was
removed. Aggregate checksum agreement remains weaker than complete state-machine
correctness; the independent semantic tests carry that separate obligation.

## Contract and units

Rust 1.100.0 / Edition 2024, one logical CPU 0, one worker, 16 shards, three
repetitions per configuration. Native keys and payloads are `u64`; all four
contenders use the same deterministic standard hasher. Request order is a fixed
xorshift stream. Each invocation performs 10,000 separate warmup actions before
the timed actions. Engine/workload order is shuffled within repetitions.

Renewal and transaction runs each measure 1,000,000 actions. Sparse expiry runs
measure 20,000 complete cycles. The latter expire one randomly chosen key,
sweep all 16 shards, and reinsert that key; a reported cycle includes all three
calls. `tx2` is one atomic two-key transaction, not one individual key mutation.
Each run finally checks that the resident key count equals its initial size.
In total, the matrix contains 48 million renewals, 24 million transactions and
480,000 full expiry cycles; these distinct units must not be collapsed into a
single API throughput number.

The renewal workload names describe deadline ranges around a fixed future
anchor. `renew-early` draws below that anchor and `renew-late` draws above it.
After an individual key has been renewed once, a later draw may move its current
deadline in either direction. These are **not monotone contraction/extension
streams**, and their names do not measure a minimum-certificate invalidation
rate. No TTL expires naturally during those future-deadline runs.

Baseline does not expose the candidate's TTL-only renewal operation. Its control
reads and replaces the scalar payload with the requested deadline. That matches
the resulting scalar state here, but cannot establish equal work for large or
non-Clone payloads. The candidate also retains boxed stable native owners where
Baseline stores these scalar entries directly. Baseline differences therefore
describe complete admitted implementations; the representation-family controls
are the evidence for the witness choice itself.

## Every configuration

Entries are median phase ns/action **[minimum–maximum of three runs]**. These
are amortized elapsed values, not request latency percentiles.

| Keys | Action | Baseline | Pair witness | Pair + cached minimum | Route + cached minimum |
|---:|---|---:|---:|---:|---:|
| 4,096 | `renew-early` | 57.999 [55.316–58.495] | 76.553 [74.208–77.374] | 76.343 [75.200–78.330] | 67.854 [67.777–68.718] |
| 4,096 | `renew-late` | 60.121 [55.874–60.168] | 78.444 [73.663–92.328] | 76.920 [76.441–78.607] | 66.204 [65.479–66.675] |
| 4,096 | `tx2` | 101.085 [100.718–103.379] | 141.555 [135.148–141.875] | 171.180 [170.047–232.279] | 119.047 [116.544–124.964] |
| 4,096 | `sparse-expire` | 1208.516 [1071.584–1245.586] | 996.661 [952.181–1019.365] | 757.233 [737.933–772.880] | 803.637 [719.894–926.869] |
| 65,536 | `renew-early` | 86.571 [85.380–88.773] | 119.028 [117.718–121.575] | 125.006 [119.109–125.191] | 116.447 [111.694–116.793] |
| 65,536 | `renew-late` | 84.104 [83.044–85.767] | 120.931 [120.499–123.317] | 121.129 [120.142–126.949] | 117.929 [110.479–118.755] |
| 65,536 | `tx2` | 135.576 [134.590–151.802] | 202.985 [188.756–241.378] | 230.575 [225.607–230.843] | 170.482 [169.259–170.886] |
| 65,536 | `sparse-expire` | 27594.691 [27301.977–28863.395] | 30434.238 [29838.227–33123.636] | 10924.029 [10222.818–13529.729] | 10918.956 [10730.154–12768.688] |

The pair is slower than the cached controls for sparse expiry at both sizes.
At 65,536 keys the same-layout cache reduces median cycle time by approximately
64%; cached route and cached pair have nearly identical medians. This is direct
within-C2 evidence that deriving the summary through native owners has an
execution cost in this workload. Source and actual machine-code inspection make
dependent owner loads a plausible explanation; unavailable PMU events prevent assigning a measured
cache-miss, memory-stall or traffic count to that explanation.

The cached pair also loses to the uncached pair for the two-key transaction at
both sizes. Adding a cached scalar is therefore not a universal improvement.
The route-only control has lower transaction medians than both pair variants,
and all candidate variants lose to Baseline in this scalar transaction test.
The design must account for summary query cost and summary invalidation/repair
cost together rather than minimizing a single metadata count.

## Limits and next discriminator

The observed guest baseline times changed substantially between C1 and C2.
Absolute C1/C2 differences cannot identify a code improvement. This report uses
only comparisons within the exact C2 build; three repetitions and a shared
guest do not establish statistical or physical significance.

The root runner's CPU values include construction, warmup and teardown. Its
memory fields are sampled process observations, not an allocation census or a
guaranteed peak. This native matrix does not provide separate phase CPU or
per-operation latency; it must not be presented as such. No hardware cycles,
cache/coherence events, physical-core reservation or topology were obtained.
The #35 hardware-admission gate remains blocked.

The next discriminating source revision implements a one-owner summary and a
compact explicit selector, preserving the same 64-byte descriptor family and
native semantic contract. Test their complete state transitions first, then
compare them against the current pair and cached controls within one frozen
build. The separate external byte screen resolves ordinary read/mixed access,
one/four-worker progress and tails using the equally monomorphic Baseline
adapter. It does not measure durable publication or recovery performance.
