# PR #158 — isolation research checkpoint, 2026-12-11

This evidence commit changes no production code and makes no completion claim.
The observations were prepared against 8b0b615b, including the independently
published metadata-unwind restoration fix in 312645e8. Later branch updates
are retained when this evidence commit is rebased for publication. The checked main is 6b95449d. No new PR or merge.

## What actually ran

- The original release harness completed 63 list-payload rows, a fresh entire
  78-row NX/hash panel and 144 Dispatch rows. Original raw data, plans, exact
  source/ELF contracts, every positive/adverse block and independent five-metric
  analyses are retained. The interrupted 39-row NX/hash prefix is preserved
  separately and is not spliced into the fresh panel. The interruption trigger
  is unknown; it is not attributed to the user, root, a deadlock or timeout.
- Payload versus its rebuilt-overwrite control: Native push throughput -51.92%,
  CPU/command +107.99%, batch P99 +112.35%, each worse in all three blocks.
  Dispatch versus core: TCP queue8192 throughput -29.27%, CPU +46.51%, P99
  +15.35%, also all three. Both candidates remain blocked. Favorable cells do
  not cancel these results. These are descriptive observations, not accepted
  causal effects; see the isolation qualification below.
- The full original Dispatch build and the separate versioned Lua v1 driver
  attachment completed. All 48 Lua functional smoke cells passed final-state
  checks, including 32 persistent cells and 56 client reopen checks. All smoke
  P99 values are explicitly non-reportable. FCALL definitions survive reopen
  without reloading. No power-loss guarantee is inferred from a process restart.
- All 24 TCP smoke cells already observed a nazo-lua thread before any Lua
  preparation, including KV-only cases. This is a concrete resource-coupling
  observation, not a measurement of every allocation, VM or synchronization.
- The unchanged original Native driver was separately linked to the actual
  full-service core feature union (json/search/key-watch included). That new
  executable is frozen but has not been timed in this checkpoint. Original
  default-Native results must not be labeled full-feature isolation evidence.
- The no-op accounting parent and candidate each passed 176 fixed-clock and
  260 all-feature library tests, with two pre-existing ignored tests in each.
  Actual test artifacts have debug_assertions=true, so exact-footprint guards
  execute. The candidate's original CI Native build also completed; no new
  performance acceptance follows from correctness or compilation alone.
- A five-pair CPU API diagnostic did not support replacing getrusage with the
  thread CPU clock (median paired CPU +10.14%, all five worse). No production
  counter was disabled or changed. This remains a diagnostic, not an end-to-end
  or tail-latency result. Earlier complete diagnostic output remains separate.

## Isolation qualification and existing work

The owned agents and builds of this session were paused during the recorded
timing windows. Later inspection found another active continuation worktree at
/workspace/scratch/fd521fa394e3. Its recorded build interval overlaps the 78/144
panels; platform, node and filesystem identifiers match. This environment's
/proc inventory did not expose that other compiler. Physical scheduling/resource
independence has not been established. Therefore no globally quiet-host or
exclusive-resource claim is made, and no particular gain/regression is assigned
to interference, compiler layout or a source mechanism without further evidence.
All observations remain intact. Future acceptance requires coordinated timing.
The external 81-row payload study is separate and is not pooled into these rows.

The source candidates and their exact patches/peers are retained to avoid lost
work: diagnostics ownership, lazy Lua completion/worker resources, borrowed Lua
argument bytes, Sentinel/Vector/Probabilistic compile closures, lazy distributed
query resources and unchanged-usage accounting. Their inclusion is not adoption.
The core13 series is likewise a research candidate, not an accepted whole bundle.
Capabilities must be applied independently to the current PR source while
preserving any separately established useful optimizations.

## Reproduction and scope

evidence.tar.gz contains the exact indexed files; files.json records each SHA256
and size. No executable is included. The source patches, locked source identities,
original builder/driver contracts, actual build arguments, gates and complete raw
results support reconstruction. archive.json identifies the archive itself.

P99 in original formal panels is whole-batch closed-loop latency, not individual
command or open-loop latency. Native process CPU/RSS/PSS include the driver; TCP
resource figures cover its server. Three blocks do not establish confidence
intervals. Existing main/core regressions, all observed memory increases and
unsuccessful candidates remain visible. Full-feature runtime enablement, remaining
capability boundaries, Write/Sync and large-object workloads, final main/current-
head correctness and performance review remain open. No completion is claimed.

The accompanying concurrency-review files add the later explicit overlap and
source-scope audit; they do not rewrite any frozen raw result or conclusion.
