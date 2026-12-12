# Typed lifecycle ordinary screen and frozen ELF handoff

Status: **Ready for the first frozen stock build; performance HOLD.** Root verified
R4 source CI48973611126: 16 successful jobs, two branch-excluded jobs. Actual
fresh default/without-Search/without-Replication suites passed411/396/210 with
zero failures or ignored tests. `source_build_enabled` now permits the first
P/N stock build only. No timing window or D demand panel is approved, and no
branch head is selected automatically.

## Frozen source and workload boundaries

The helper branch is based on `c7218b734c300c207c6f69959338aad2eb4e9fb3`.
The current product pins are P `c7218b734c300c207c6f69959338aad2eb4e9fb3` /
tree `080fec200f737e4b37a514b3742de488670668e4`, and N
`53d5476e0b152e5581ef0699f5bdbab9110ea0a7` /
tree `079a200217ee08091da616d044044ceed0988419`. The old `35d` combination and
its failed CI remain historical evidence, not this study's candidate.

The ordinary screen has 15 Memory cases: Native, Embedded Commands, Embedded
Request, TCP with one connection and TCP with four connections, each running
GET, SET and mixed20. It reuses the exact d8df workload, four AA pairs, four AB
pairs, qualification thresholds, tail-sample rules, order and AB alerts. There
are at most 120 AA and 120 AB windows. All AA finish before any eligible AB;
AA-ineligible cases get no AB windows. No retry, replacement, AA subtraction or
new single-noise cancellation rule is introduced.

TCP4 retains the original 64-byte values and 1024 keys; the other surfaces use
32-byte values and 64 keys. All use pipeline 16. Commands and Request inherit the
Native case parameters. All nine default server capabilities are compiled in;
the experimental `research-uring` feature is not part of this release build.

## First build, then immutable ELF consumption

Once root has frozen an eligible source and reviewed this helper, the build
workflow creates new source worktrees and new targets separately for P and N.
It requires actual Rust 1.100.0, default O3 / CGU1 / ThinLTO / debug1, clean source
trees, matching source contracts, every local first-party artifact `fresh=false`,
and actual rustc source/out-dir identities belonging to that arm. Environment
dictionaries are copied when selecting an arm so N cannot rewrite P's recorded
target. The helper input ledger is captured before preflight and checked again
before publishing the receipt; the receipt retains that original ledger.

Each arm's first build links and retains server, Native driver, Commands driver
and the unchanged original D demand driver. The shared wire driver is compiled
once. Every ELF and required rlib is checked before that arm's target is removed.
The payload therefore contains nine ELF files. A later demand consumer can use
the retained D driver without rebuilding the product or driver. Its measurement
protocol still needs a separately reviewed identity/subset adapter.

The build step executes only the inherited Native `shards` identity query; it
does not run timing cases or the D driver. Build success is not performance
acceptance. Root reviews the actual manifests and exact source correctness, then
commits a review at
`research/pr158-session-a/typed-lifecycle-default-20261212/REVIEW.json`, outside
the frozen helper inputs. The build emits a HOLD template with every correctness
decision false; no approved review is included in this preparation.

The measure workflow downloads the fixed producing-run artifact once, verifies
the receipt, helper, sources and all ELF hashes, and only invokes those binaries.
It has no Rust installation, Cargo invocation or build fallback. Changing a
helper input after the first build invalidates the payload; new review/evidence
belongs outside the immutable helper directory.

Both stages require an exclusive resource lock. Local execution must use
`/workspace/scratch/nazo-state-pr158-heavy.lock`, inode 265119; a GitHub runner
uses its own new lock. The private measurement child verifies its original
parent PID/start time, session/process group, actual owned stdout/stderr handles,
in-progress launch receipt, still-held resource lock, fixed budget, allowed OS
environment and exact output/work/storage directory incarnations. The outer
original owned/framework files remain byte-identical to their reviewed sources.
The new owner_signals adapter records INT/TERM without asynchronous exceptions,
delivers cancellation only at owned-handle wait points, and retains a waitable
leader until final group signaling. A scoped Linux subreaper reaps only adopted
children of that owned group and restores its prior setting. Any abandoned
descendant invalidates the command even after cleanup. Failed cell storage is
read/copied only after the owned group is quiescent.

Actual measurement affinity, physical-core groups and visible ancestor CPU
quotas are recorded and checked. This does not establish host exclusivity or
equivalence to the old nine-CPU environment. Every ordinary ratio, alert,
invalid/partial window and insufficient-tail result remains visible.
`COMPLETE_DESCRIPTIVE_ONLY` and a successful CI exit never set
`performance_accepted=true`.

## D demand followup remains disabled

Static comparison of c721 and dfae found the core source tree, `embedded.rs`,
`resp_codec.rs` and both Cargo manifests unchanged; public exports are unchanged.
The seven original D inputs use compatible memory/write/sync constructors,
connect/command/request and RESP APIs. Their required extern crates are
`nazo_state`, `nazo_state_server`, `serde_json`, `sha1` and `libc`. The pulse thread's
Send/Sync obligations still require the first real link; no compiler result is
claimed by this static check.

`demand-subpanel-proposal.json` preserves the prior 12-case proposal: eight steady
cases for unused/activated GET and hot EVAL, including the old Embedded Write
counterexample; real first EVAL on Embedded/TCP Memory; and first/hot activation
pulses against TCP Memory/Sync GET traffic. The proposal has six blocks,
576 AA/AB cells and 24 separate smoke cells. These counts are not an implemented
or executed demand gate.

The old D controller binds its old source/correctness envelope, 54-case/1728-cell
inventory and two cache-oracle support files absent from the current tree.
Merely changing source SHAs cannot inherit its acceptance rules. A future small
adapter must preserve true constructor-to-first-ACK accounting, no cold readiness
PING, deferred cold memory sampling, unused/active resource ledgers, fixed-rate
activation windows, whole-process/phase CPU separation and normal storage reopen.
If those boundaries cannot be preserved in a small adapter, keep it disabled.
The earlier f7ca→c752 negative evidence and D HOLD decision remain applicable as
counterexamples, not as current-combination results.

## Lightweight validation

Only controller tests may run during this preparation:

```sh
python3 -B -m unittest discover -s tools/research/pr158_typed_lifecycle -p test_study.py -v
python3 -B -m unittest discover -s tools/research/pr158_typed_lifecycle -p test_owner_signals.py -v
```

These use synthetic nonexecuted ELF files and short owned Python probes. They
check cached/stale sources, shared targets, mutated ELF/helper bytes, incomplete
review/correctness, direct-child and altered ownership/budget/environment/storage
boundaries, an unlocked resource lock, zero AB invocations after AA rejection,
and retained failure storage. They do not compile or exercise any product.

Reused immutable file identities are in `provenance.json`; the compact pending
actions and evidence positions are in `CHECKPOINT.md`.

The source gate controls this study's P/N stock build only. The unchanged existing `ci.yml` also runs ordinary Cargo CI on a future helper push; it is not a repository-wide no-compilation switch. R4 differs from R3 only in one test fixture and documentation; the static D API comparison remains applicable, with actual linking still required.
