# Session G: finite Native TimeSeries packed-protocol study

This is a preregistered harness, **not an executed result or an adopted optimization**.
It extends the previously executed Native v1 framework; it does not rebuild that
study's evidence archive or erase any negative result. `contract.json` is the
machine-readable frozen contract for the new comparison.

## Exact causal source and builds

| Role | Exact immutable source | Purpose |
|---|---|---|
| Baseline | `6d3a294a5842630c5371b8abed2e6cbaa12bdd24` | Native v1 causal control |
| Candidate | `8c6b5d27d3cb7fa3b68932164bafcab8c4f77fe6` | Native packed v2; production source equals `32c41db1` after formatting |
| Legacy peer | `fd4f648f7c6a4225071186e6448045717e7799e8` | Actual Lua peer, correctness only |
| TimeSeries-off peer | Candidate source, explicit reduced feature build | Terminal disabled-capability correctness only |

Both causal arms are completely clean exact commits. **No baseline patch is
applied and no source-manifest entry is rewritten.** Historical
`baseline-distributed.patch` / `baseline-control.json` describe the old study
and are not inputs to this controller. The new parent already contains the
relevant distributed predicate and correctness fixes.

The controller creates detached native Git worktrees at one absolute source
path, disables sparse checkout in each new measurement worktree, and executes
that exact commit's original `tools/source_manifest.py check`. This materializes
the tracked tree through Git's shared object store; it neither downloads old
Actions artifacts nor copies a source archive through model context. A failing
whole-tree gate is recorded and stops the run. It is never converted into a
partial-manifest pass. Completed sources are moved with `git worktree move`;
original build receipts retain their original build path and hashes.

Build serially with Rust/Cargo **1.100.0**, O3, LTO off, debug 0, CGU 128,
incremental off and two jobs. Dependencies use `--offline --locked`; the causal
Cargo.lock hashes must match. The inherited G builder records Cargo JSON,
exact compiler/profile/environment, clean source identity and ELF hashes. It
builds the full production service union and its Native/EmbeddedCommands/wire
drivers. The exact core/service feature sets are in the contract. Reduced
features and `research-uring` are forbidden for performance arms. Off/legacy
builds are interoperability controls, never substituted into the causal arms.

## Inherited measurement and evidence

The pure Rust/std `driver.rs` and `build_driver.py` are unchanged. The existing
ready/measured barriers, process CPU/RSS/PSS snapshots, per-response byte oracle,
fixed histogram geometry, finite sampling ceiling, final state oracle and
cleanup paths are retained. `wire.py` and the TimeSeries canonical comparator
remain the binary-safe public-response oracle; canonicalization only handles
unordered outer results, never float rounding or timestamp truncation.

The earlier native study's 13 actual interoperability checks, startup
connection-limit failure, old large-LATEST failure and large-timestamp Native
v1 network expansion remain historical evidence at their original versions.
See [original study commit](https://github.com/nazozero/nazo-state/commit/b0f8dcf7ed413739128c41d640772d951fd026c3)
and [original protocol run 48776681734](https://github.com/nazozero/nazo-state/actions/runs/48776681734).
The old raw large-timestamp response changed from 8,795 to 33,058 B; that does
not become a packed-candidate result. The old A/A mixed50 median +6.552% warning
also remains uncertainty evidence and is never subtracted from measurements.

## Predeclared panels

The full panel keeps the original eight cells and adds two codec risks:

| Cell | Purpose |
|---|---|
| `kv-get` | Full-feature service with TimeSeries unused, one local service |
| `ts-range-local` | Ordinary local compressed TimeSeries range, one service |
| `queryindex` | Key-only distributed query |
| `mget` | Latest sample and labels |
| `mrange-regular` | Regular millisecond timestamps |
| `mrange-aggregate` | SUM aggregation |
| `mrange-latest` | Retained source / open compaction context |
| `mrange-large-regular` | Favorable compression, exact large timestamps |
| `mrange-short-raw` | Two-sample blocks, raw fallback overhead |
| `mrange-large-irregular` | Irregular large timestamps and broad finite float bits |

The separate `mixed-v1` panel times `mrange-large-regular` and
`mrange-large-irregular`. Its baseline is **v1 coordinator + v1 peer**; its
candidate is **v2 coordinator + the same frozen v1 peer**. Both complete service
processes count toward CPU and memory. The required transport sequence is one
v1 connection for the baseline and v2 rejection followed by one fresh v1
connection for the candidate. The extra setup/negotiation is inside timing.
No claim about mixed-version cost is inferred from an all-v2 panel.

There are four series per cohort and 1,024 points per series, except the short
cohort's two points. Each arm first seeds all series on its coordinator, checks
every timestamp and exact finite f64 bits against deterministic inputs, and
freezes the standalone public oracle. Odd series are then moved by public seed
and delete commands to the peer. Every fanout reply must equal that same
standalone result before timing, each timed reply must match its complete byte
oracle, and final public responses must still agree. No error-response
throughput, shorter result or omitted field can count as success.

Irregular data uses a fixed xorshift sequence, broad finite exponents, arbitrary
mantissa/sign bits and strictly increasing timestamps above 2^53. Public decimal
input and output must roundtrip to the exact expected f64 bits. This cohort is
not a substitute for codec-level NaN/Inf/signaling-NaN tests; public storage has
its own semantics. The original regular/large/LATEST cohort values are retained.

Each panel runs four exact-ELF A/A pairs, then four A/B pairs, in the unchanged
balanced order AB, BA, BA, AB. A/A windows target 1 s; A/B targets 1.5 s, with
200 ms warmup, at least 1,000 samples and a 15 s sampling ceiling. All six
original per-cell A/A gates remain: median paired ratios 0.95–1.05 for
throughput, server CPU/op, client CPU/op, RSS and PSS; 0.85–1.15 for P99.
Incomplete, zero/nonfinite, duplicate or insufficient pairs fail their cell's
gate. The failed cell alone skips A/B and remains inconclusive. No samples or
negative results are removed, and A/A is never a bias correction.

The full panel has a fixed 900 s budget and mixed-v1 600 s. The whole build and
research controller has a fixed 7,200 s budget. Insufficient remaining time,
failed builds, failed oracles and unfinished panels are preserved as incomplete;
there is no runtime extension, automatic retry or automatic adoption.

## Network, connections and real compatibility

Before each timed cell, the inherited reset-aware transparent proxy observes
three untimed requests. It saves every connection's raw application request and
reply, their hashes, accept/close boundaries, protocol versions and byte counts.
Full v1/v2 panels require exactly one connection of the selected version;
mixed-v1 requires the explicit sequence above. Reports include per-operation
connection counts as well as bidirectional bytes. The proxy exits and the
coordinator is reconfigured to the direct peer before timing. These are
calibrated application-byte observations, not exact timed network counters;
IP/TCP headers and retransmissions are outside scope.

Untimed actual compatibility additionally sends the **new v2** coordinator to
an actual v1 peer, an actual old Lua peer and the real TimeSeries-off build.
DB7 selection, a DB0 decoy, fresh retry connections and real public oracles are
retained. Native v1 must answer large LATEST exactly; legacy peers must return
the established explicit unrepresentable-context error. Disabled capability
must remain terminal. All original logs and negative replies are saved.
This tests new v2 negotiation; it does not relabel the old study as newly run.

## Execute after independent review and resource isolation

Run only while holding the agreed cross-session `heavy.lock`. This controller
never acquires somebody else's lock or kills somebody else's processes.

```sh
CARGO_HOME=/workspace/scratch/024e410a9d99/g-cargo python3 \
  /workspace/scratch/024e410a9d99/nazo-state-g-study/tools/redis_compat/pr158_native_ts/cloud.py \
  --repo /workspace/scratch/024e410a9d99/nazo-state-g-study \
  --output /workspace/scratch/024e410a9d99/g-packed-study-results \
  --cargo /workspace/scratch/59073e5e7fc1/audit-toolchain/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/cargo \
  --rustc /workspace/scratch/59073e5e7fc1/audit-toolchain/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/rustc \
  --coordinator-cpu 0 --peer-cpu 1 --client-cpu 2 --execute
```

The output path must be new. Omitting `--execute` writes only the concrete plan;
it starts no build, product service or performance measurement. CPU IDs must be
three distinct allowed logical CPUs; affinity alone is not physical exclusivity.
A typical estimate is 20–60 minutes for three full builds plus the off peer,
then roughly 5–15 minutes for compatibility and finite panels; host/cache effects
can change this estimate, and the declared hard budgets remain unchanged.

`python3 preflight_checks.py` exercises controller and source-identity rejection
cases, exact seed construction, complete features, fixed panels and A/A gates.
It does not compile or launch the product. Static checks are not runtime evidence.

## Explicit remaining coverage

Native API and EmbeddedCommands **performance is not timed by this panel**.
The G builder emits their exact full-feature drivers, which can support a
separate predeclared `kv-get`, `ts-range-regular`, `ts-range-irregular` control
panel. Do not infer those results from local TCP. Write/Sync performance and
reopen guarantees, peak concurrency, open-loop P99, physical-machine scaling,
other platforms and long-duration stability remain separate evidence. CPU
snapshots include both active services; RSS/PSS are barrier observations and
VmHWM is process-lifetime high water, not per-query peak allocation.

All raw runs, histograms, captures, build receipts and failures remain in the
external output directory. Preserve its references; do not rearchive old ZIPs.
