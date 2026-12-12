# Lua resource Arcs R1: remote paired gate source

**Status: source preparation only. No compiler, test ELF, service, driver,
benchmark, workflow dispatch, ref update, or PR change has been executed by this
kit preparation.** Root owns source review, helper publication, and CI execution.

## Frozen product identities

| Recipe role | Product commit | Product tree | Meaning |
| --- | --- | --- | --- |
| `parent` | `e27c12ea46c95430ceeb7685865c12c0f16ba992` | `fc2ce6a8267baf26254374427f5e34022ed97068` | f1 plus the exact common `cfg(test)` observers and seven oracles |
| `native` | `154d13ce16269b2eff8ff700f1c0b22e87032db3` | `1cff755b29f21270ad0fe8b738032964ea290fe3` | Same common oracles plus only the three Arc owner laziness change |

Both leaves have parent `f1b59373a5bdf80f66356704ddfb9b82a5a06b51`.
Their complete source manifests have 2,726 entries and respectively SHA-256
`7003c085fbfdaa232ccdb3a1b6fe046778205042cefa5aeaaf7192a9073c1dc6`
and `4ca7ef2e528ba3382ac5b6662bec4492b4a6a84162182da4584401eecef7fbe0`.
These are actual published/fetched product identities, not the earlier overlay
trees whose manifests had not been refreshed.

The preparation checks each leaf's parent/tree, exact changed path roster,
source-manifest path roster and count, supplied manifest hash, and the five
changed source bodies against the reviewed packet. It checks all Cargo, original
Config/bootstrap/RNG and transport sources listed in `product-pins.json` against
f1. It does not locally rehash every unchanged source file during the performance
window. Remote gates run the original complete `source_manifest.py check` before
and after execution. The full product commit/tree remains authoritative.

The common/candidate difference is only `script.rs`, `script/library.rs` and
the source manifest. The identical test module is Git blob
`ef508606507640f71a9ccb200ee95918296acd46`. The production change does not alter
busy ownership, worker threads, completion routing, VM semantics, storage, Cargo
dependencies or features. The inherited `native` recipe role is a candidate
label; both ordinary service builds have the entire default feature union.

## Fixed execution roster

| Per arm | Configuration and actual acceptance |
| --- | --- |
| Resource oracles | O0 default-feature lib test ELF; list exactly the seven `script::vm::resource_tests::` names, then execute all seven; require exact pass/ignore counts |
| Config lifecycle | Original `lua_runtime` integration ELF; exact `script_and_function_settings_share_only_their_own_lifecycle`; one test |
| Bootstrap/recovery | Original `tcp` integration ELF; exact three `protocol::lua_bootstrap::` tests, including their existing TCP/embedded recovery contracts |
| No-Lua boundary | Actual `cargo build --no-default-features --lib --bin nazo-state-server`, in a distinct new target; require normal lib and service executable producer, no Lua packages |
| Normal artifact production | Unchanged reviewed normal recipe: one default O3 service build, five original Rust drivers, six actual ELF bodies |
| TCP RNG | Unchanged original `lua_random.run` on that verified normal server, Memory and sync-group, RESP2 and RESP3; expected 118 original canonical rows per mode |

The expected paired total is **22 actual Rust test executions**, two actual
no-Lua lib/bin builds, ten retained correctness ELF bodies (three test executables
and two services per arm), twelve retained normal ELF bodies, and 472 original
canonical RNG observations. These are success requirements, not results claimed
by source preparation. No new feature matrix or unrelated test suite is added.

The same resource oracle observes the initial owner count. Its independent
resource-profile acceptance is `3` for common and `0` for candidate, exactly
once. All seven test bodies, identity/reset/RNG assertions and RESP expectations
remain identical. Printed struct sizes are recorded as actual O0 layout
observations; they are not advertised as normal runtime RSS measurements.

## Compilation and artifact contracts

Correctness uses Rust 1.100.0, O0, debug0, CGU256, LTO off, debug assertions and
overflow checks on, jobs1 and no incremental build. Default and no-Lua outputs
use distinct directories under a new `correctness-target`. Every repository-local
producer must report `fresh=false`; raw Cargo JSON, verbose actual rustc argv,
feature/profile closure, Cargo.lock registry checksums and local source-manifest
identities are preserved. No dependency/source change, feature normalization,
CPU specialization or stale target inheritance is allowed.

The three default test targets are compiled in one Cargo command. Their exact
executable paths, and the service binary linked into the original TCP test by
`CARGO_BIN_EXE_nazo-state-server`, come from actual Cargo artifacts. The original
TCP test runs while that actual binary still exists in the same target; no
guessed replacement path is used. The no-Lua actual build has its own target.
Every correctness ELF is preserved as a complete gzip body, then decompressed
streaming to verify its original SHA-256 and size. The executable bodies are
checked again after tests; no arm can overwrite another arm's target or body.

Normal compilation is deliberately separate. `build.py`, `ci-build.py`,
`common.py` and the engine CI branch exclusion have only reversible source
identity/label substitutions from `lua-completion-event-normal-kit/kit`.
Sixteen remaining recipe files, including all five driver's two underlying Rust
sources and frozen original builder/run/summary/shell inputs, remain byte-for-byte
unchanged. Normal release flags stay O3, ThinLTO, debug1, CGU1; no service override
is introduced. Existing fresh first-party producer checks, exact three normal
rustc commands, five links, full feature closure checks and six-ELF archive rules
are preserved. The O0 tests do not count as optimized correctness or performance.

The new combined workflow adds correctness, RNG and pair-comparison steps. It
is therefore **not** described as a byte-identical original workflow. Its normal
builder command and normal upload contract are checked against the original
steps. Dependency downloads occur inside actual supervised Cargo/normal stages,
so a missing dependency is retained as a real preparation/build failure; no
uncaptured standalone workspace fetch or unrelated workspace metadata is made
an O0 prerequisite. The normal builder's own original metadata/preclean recipe
remains unchanged. Registry/cache reuse cannot satisfy first-party freshness.

## Original RNG contract and failure evidence

The worker imports `lua_random.py` and `wire.py` from the pinned product checkout.
It executes the original `run` and its requests, coercion/failure ordering,
SCRIPT/FUNCTION flushes and own-DUMP restore operations unchanged. It uses the
transport's already-existing `wire.recording()` context to retain raw actual
requests/replies and transport errors. There is no Connection replacement,
copied RNG algorithm or changed service budget.

An outer TemporaryDirectory subclass copies native `*.log` only when the
original ExitStack has already stopped/waited the service and closed the log,
immediately before original temporary-directory cleanup. This preserves server
failure logs without changing requests, directory lifetime during the scenario,
process launch or shutdown. The exact observer adapter is explicit in receipts.

On success the original returned canonical row lists are saved in full. On
failure the raw wire observations and their actual count remain available,
together with traceback, child exit, timeout and cleanup evidence. A run that
never returns canonical rows records `canonical_row_count: null`; partial raw
wire observations are never relabeled as zero or as complete canonical tests.
PING attempts, HELLO, DUMP and port values in raw transport evidence are retained,
but only the complete original ordered canonical rows are compared across arms.
This is paired preservation of the original contract; no different Redis
reference has been silently substituted.

## Ownership, interruption and archival

`owned.py` and `cargo_messages.py` are copied verbatim from the reviewed registry
gate helper. The supervisor captures the exact process group, bounded deadline,
SIGINT/SIGTERM/SIGKILL grace, wait result and group absence. The original test
service helper and RNG process helper create no nested sessions. No global
process scan or kill is used; a reaped PID/group number is never signaled.

The normal builder already owns nested Cargo/rustc groups. It runs in its own
workflow step and retains its original top-level/nested cleanup proof; the old
flat-group helper is not wrapped around it. RNG cannot start the product unless
normal source/profile/body checks and that actual quiescence proof all succeed.

No new work, raw log inspection, ELF hashing or raw-evidence traversal is allowed
when an owned writer's cleanup is uncertain. Only the orchestrator-owned failure
receipt is archived in that case. Cleanly reaped compile or test failures keep
their original raw stdout/stderr and any actual test summaries. A test process
without a summary has unknown pass counts, not fabricated passing/zero counts.
No retries replace failures. A no-Lua build may still run after a cleanly reaped
default failure, and the separate normal step may still run; the failed workflow
step and incomplete pair gate remain failures.

The combined workflow only starts normal compilation after the correctness
supervisor publishes `quiescent=true` from its actual finished receipt/archive.
RNG is scheduled only after the existing normal wrapper succeeds, and checks
its nested cleanup proof again. Thus `always()` cannot start new same-runner
writers or services after an uncertain earlier cleanup. A skipped downstream
stage remains missing/incomplete evidence; the comparison cannot pass it.

Artifacts separate normal bodies, O0/RNG raw evidence and small pair inputs. The
comparison job downloads only summaries, requires both exact source arms, actual
matching compiler/feature/profile closures and test names/counts, and compares
all original canonical RNG rows. A missing or failed arm cannot produce a pass.

## Scope and next decision

The source package retains the reviewed production/common patches and the
original source review. Its earlier `GATE_PLAN.md` was a proposal; the fixed
remote runner upgrades its minimal no-Lua check to an actual build and explicitly
executes the three original bootstrap tests. The standalone normal recipe is
reused in full to avoid a second future artifact build.

Even a complete successful CI pair will not establish a performance win. Root
must inspect actual artifacts and schedule ordinary TCP/embedded, first-use and
steady Lua performance controls under the same full-feature/durability contract.
Prior adverse worker/completion candidates and the public-mutation registry
counterexample remain negative evidence. This three-Arc candidate is independent
of worker, busy and completion changes; an allocation count alone is no basis
for adopting it or closing PR #158's global task.
