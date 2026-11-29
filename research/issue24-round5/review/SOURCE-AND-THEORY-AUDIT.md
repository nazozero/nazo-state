# Independent static audit of the first round-five source

Date: 2026-11-29, Asia/Shanghai. Scope: read-only review of the new
`theory/BOUNDED-ACTIONS.md`, `theory/TRANSITIONS.md`, and three Rust source
files below. No build, test or timing was executed by this reviewer.

| Source | SHA-256 at review |
| --- | --- |
| `prototype/src/lib.rs` | `2d0f42ad352157c1da3b09fc61c27053f2128d8b01ded67e4f1433a594457d9b` |
| `prototype/src/coimage.rs` | `b0de7c225b0b4718891f35100494418cf3fb6308e7785d352ac705a55acd600f` |
| `prototype/src/main.rs` | `bc55471cb63802dddb328e08cef2d4c24af954406e7451f73e3266ceaa760692` |

## Reviewed conclusions

The source matches the scalar algebra for its declared fixed grid and
even-size complement families. No correctness blocker was found in static
review. The six newly written tests have useful independent raw-array
oracles; this statement describes source, not successful execution.

* `FactoredTags` preserves `logical[i]=residual[i] XOR tag[row(i)]` and
  `logical_column[k]=residual_column[k] XOR image`. `image` is the XOR of
  row tags for odd replica count and zero for even count. Point assignments
  compute a logical delta before changing residual/cache, so tags do not
  corrupt absolute values.
* Direct materialization updates both values and cached columns; eager
  tags skip all raw writes. The latter is the relevant simple control for
  eliminating aggregate maintenance. The even-replica case correctly gives
  both eager and factored variants zero aggregate fanout.
* Both right-hand sides of a two-action batch are computed before either
  row mutation. Tests explicitly distinguish this from sequential action
  composition, including singular full-mask feedback.
* The complement-family `GlobalLazy` computes the feedback from residual
  sum, one residual coordinate and the current tag. For even size the global
  XOR is unchanged by a common delta. `EagerCoimage` changes all derivative
  slots except the updated raw coordinate, which is the correct derivative
  incidence. Its deliberate inefficiency is identified in the README;
  global lazy and the action witness are explicitly one algorithm.
* Throughput uses `black_box` on each operation, the mutable state and the
  returned values. Every returned value enters a checksum. Every final raw
  coordinate, and every grid column, is checked outside timing. These are
  reasonable source-level elision defenses; inspecting the actual compiled
  hot path remains a separate evidence task.

## Measurement boundaries checked in the README

Latency and whole-trace modes are separate. Per-operation latency includes
clock overhead. Construction timing starts from an allocated input; input
generation, trace construction, verification and destruction are not in
the operation timing. The full direct expected state and request trace stay
allocated during the measured pass. Reported vector capacity and struct size
describe the measured representation, not complete process RSS. No allocator
census or PMU measurements are asserted. These boundaries are disclosed.

The tiny binary test exhausts initial 2-by-2 binary states and
row/column/mask choices, then executes a fixed mutation script for each.
It should be described as bounded exhaustive initial-state scripts, not
exhaustive independent enumeration of every state/operation pair or all
possible operation histories. The broader mixed tests use deterministic
finite traces and are not parameterized proofs.

## Theory audit

The source-free common-image/coimage bounds, singular-safe additive update,
feedback rank factorization, arbitrary-history closure and reachable gauge
count follow from the stated assumptions. Their model restrictions are
essential. Raw values remain fully represented; derived caches do not add
new logical information. Full coimage rank is not an unconditional cache
necessity once raw probes are allowed.

The fixed-support raw-assignment theorem passes the independent derivation
in `OVERWRITE-COMPLETION-REVIEW.md`. Its `L+P_J` target correctly accounts
for unread erasure, and the additional `CP_J` target is necessary to repair
the future cache. The restricted adaptive-write claim is stated correctly.

The complement construction was initially suggested by this reviewer and
then developed jointly. Review of its final writeup is not an independent
discovery or a priority check. Root/theory review and raw-oracle execution
provide distinct validation roles; neither is a Lean/kernel proof.

No runtime, native object, TTL, concurrent publication, persistence or full
engine performance conclusion follows from these scalar prototypes. The
new workload is not a repaired measurement of the old cyclic-product
workload. The old dense-state result remains an inherited valid counterexample.
