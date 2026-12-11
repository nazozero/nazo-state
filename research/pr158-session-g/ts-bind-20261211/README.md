# Session G — private TimeSeries binding candidate

Status: **prepared, not compiled or measured, not an accepted optimization**.
The branch is isolated from A's integration and from all other G studies.
Its exact parent is `7b434a55b2d6718453ed5857234efed7c9eda8cb`.
The architecture review originally read `fcc83e90960a2a588eda794d59a133e05526d23f`;
7b434's TimeSeries production module is byte-identical to that version and adds
A's independent minimal-capability test correction elsewhere.

## Narrow change and private contract

The existing runtime already owns `Arc<E>` for `E: EngineSource + Send + Sync`.
A private object-safe `Executor` entry, implemented generically for `E`, lets
`Weak<E>` unsize to `Weak<dyn Executor>`. The GAT-based `EngineSource` itself is
never turned into a trait object. On a task, the generic implementation still
borrows the engine through the unchanged `with_engine` operation.

One `OnceLock<Binding>` stores that weak source and a `Weak<Waiters>` together.
The first successful binding publishes the complete pair; another bind returns
exactly `time-series query executor already bound`. There is no closure adapter
allocation, new registry, strong runtime owner or shared-signature change.
`Waiters`, `EngineSource`, runtime initialization and the bind signature are
unchanged. `Budget` remains an `Arc<AtomicUsize>` charge; it is not changed to
an `Arc<Coordinator>`.

This is an explicit private contract change, not a claim that every historically
constructible internal alias interleaving is equivalent. In the parent, two
independent OnceLocks could retain settings A and an executor closure for B:
A writes its settings, B's settings write loses but B's executor write wins,
then A's executor write fails. Dropping A leaves the old settings slot dead,
while B's actual closure can still execute. Reusing the settings slot as the
new executor's settings without making the binding atomic would change that
behavior accidentally.

`parent_alias_counterexample.rs` is a **private interleaving witness forced by
the original settings-write statement**, followed by actual original bind
calls. It is not an observed naturally scheduled race and is not a public
constructor vulnerability. The fixture drops A's source and Waiters, then
checks B's original executor still returns its real arity reply. The candidate's
separate tests define the complete-pair contract under repeated and concurrent
binding, then discard the losing pair and execute through the winning pair.

At this base, `runtime::bind` creates a fresh default Waiters/Coordinator and
binds it before publishing runtime owners. `EmbeddedCommands::new` also creates
a fresh default Waiters/Coordinator and does not call this TS runtime bind.
Neither public constructor shares one Coordinator between different Waiters.
The optional cluster Weak registration remains in its original position and
is not included in the new source/settings-pair contract. Artificial aliases
with different cluster owners are not promoted to a new supported public API.

A approved the narrow independent Weak executor work in
[comment 7626924456](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7626924456).
The paired-binding private-contract boundary was separately recorded in
[comment 7627071988](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7627071988).
A still owns the final interpretation and combined-source integration. G does
not overlap A's lazy Coordinator-owner work or D's shutdown helper.

## Ownership, failure and shutdown proof obligations

A warm dispatch borrows `self.binding.get()`. It does not clone either Weak.
Only first queue creation clones the pair, once, into the payload of the
already existing receiver Arc. Four workers clone that Arc and no runtime
owner. The queue capacity remains 64 and the first dispatch still starts four
workers. The receiver payload grows by the pair; no extra receiver Arc or
new queue allocation site is introduced. Actual bytes are still unmeasured.

`Binding::execute` owns its Task parameter. Source, Waiters and client upgrades
occur in the original order and all three eager upgrade expressions remain.
Missing/closed owners return through the same silent-drop path. Their local
strong owners are destroyed before the Task parameter, including unwind.
Task's budget is still its last field. Thus the source lifetime ends before
its task's charge is returned, and the worker catch boundary sees the task
fully destroyed before it publishes the existing worker-failure reply.
Moving Task ownership into an outer worker scope, or passing it by value into
a method while keeping its source Arc in the caller, would break this order;
this candidate does neither.

The workers retain weak runtime links only. Coordinator owns the sender;
workers own the receiver; tasks own their charge Arc, not the Coordinator.
Dropping runtime owners therefore eventually disconnects and drains/drops
queued work without a sender/receiver/runtime ownership cycle. A partial
thread-spawn failure still drops the local sender and disconnects any already
started workers. Failed queue admission drops its Task and refunds its charge.

The with-engine query body is unchanged except removing three now-redundant
borrow layers. Authority, user, deadline, diagnostics, tracking, error/reply
handling and client wake behavior remain. All transport/query helpers after
that entry and all Task/Budget declarations retain exact parent bytes.

## Static operation accounting, not measured benefit

| Operation | Parent | Candidate |
|---|---|---|
| Bind adapter Arc allocations | 1 | 0 |
| Bind Weak increments | 3 (settings slot, source, closure settings) | 2 (one pair) |
| First queue receiver Arc allocation sites | 1 | 1, with a larger payload |
| Four worker receiver Arc clones | 4 | 4 |
| Four worker execute Arc clones | 4 | 0 |
| First-use source/settings Weak clones | 0 | 2, once for the pair |
| Warm dispatch binding clones | 0 | 0 |
| Task source/settings/client upgrades | 3 | 3 |
| Task budget Arc clone | 1 | 1 |

The old two OnceLocks are replaced by one larger-payload OnceLock. This is
expected to reduce Coordinator storage, but the actual compiler layout must
be compared before claiming a resource gain. No increase in unbound/embedded
Coordinator storage is acceptable. No absence-of-allocation statement is a
zero-CPU-cost statement. The separate CI contract retains first-use bytes and
warm caller-thread allocations to expose a transfer of cost.

## Tests prepared for isolated CI

Nine common parent/candidate tests cover idle weak ownership/no queue,
four-worker startup and queue saturation/refund, missing source and closed
client, isolated missing Waiters with live source/client, queued expired
requests and missing clients, source/budget/panic-reply destruction order,
eventual owner/queue teardown, a temporary GAT engine view, and actual layout
plus caller-thread allocation observations. They issue an incomplete TS.MGET
that returns before any remote request; no external service is contacted.
Existing integration tests remain responsible for normal TS command semantics.

A second read-only reviewer found a legitimate test-observation race: the last
Budget can publish byte-count zero before dropping its Arc field. The common
teardown test now waits for both zero bytes and the final strong count, rather
than treating that scheduling interval as a product failure. The tests have
not yet run. Two additional candidate-only tests define paired first binding;
one parent-only witness preserves the old internal split state.

The common test module uses a test-only System allocator wrapper with constant
thread-local counters. It reports `[calls, requested_bytes, dealloc_calls,
realloc_calls]` for bind, first dispatch and warm dispatch in the caller thread.
It does not measure every worker's allocations, total process memory, CPU,
throughput, P99 or network cost. All such stronger claims remain out of scope.
The actual Coordinator, old layout model, Waiters and field offsets are printed.

## Exact validation recipe (not executed)

Use isolated hosted CI with Rust 1.100.0. Freeze the exact published candidate
SHA before creating either arm. Materialize both arms with native Git in turn
at the same absolute source path; keep separate target directories and record
original HEAD/tree/manifests, profile/features, source relocation and actual
commands. Do not run this preparation during another agent's local workload.

The candidate's committed common module is the source of both common fixtures.
For the exact parent, `prepare_parent_tests.py` checks both original clean
commits, copies those test bytes directly by filesystem path, and appends only
the two test module declarations. It records an explicit dirty test-only
overlay and unchanged parent production prefix. It never edits the parent's
manifest to pretend those injected fixtures were part of the original tree.
It does not build or run code. Its receipt must be outside both source trees.

```sh
python3 "$G_TS_CANDIDATE_SOURCE/research/pr158-session-g/ts-bind-20261211/prepare_parent_tests.py" \
  --parent "$G_TS_SOURCE" --candidate "$G_TS_CANDIDATE_SOURCE" \
  --candidate-sha "$G_TS_EXACT_CANDIDATE" --receipt "$G_TS_RESULTS/parent-test-overlay.json"
```

Run these common tests once per arm, with `G_TS_FEATURES=timeseries` and then
`G_TS_FEATURES=lua,json,search,replication,cluster,sentinel,vector,timeseries,probabilistic`.
Retain the whole logs and the Cargo JSON/build metadata in CI artifacts.
Use the repository release profile unchanged: debug=1, thin LTO, one codegen
unit, no undocumented environment overrides. Capture the actual compiler and
feature/profile identity. A companion whole-product correctness CI remains
required separately.

```sh
cargo +1.100.0 test -p nazo-state-server --lib --release --locked \
  --no-default-features --features "$G_TS_FEATURES" \
  timeseries_cluster::bind_tests:: -- --nocapture --test-threads=1
```

On the candidate also run `timeseries_cluster::binding_contract_tests::`;
on the declared parent fixture also run `timeseries_cluster::parent_alias_counterexample::`
with the same flags. A successful recipe is 36 common test invocations across
two arms/two profiles, four candidate-contract tests and two parent witnesses.
Every failure and every reported resource observation must remain visible.
Do not retrofit thresholds after reading results. `ci-contract.json` contains
the frozen resource gates and is disabled until an exact candidate is published.

For source-only verification (no compiler/product execution):

```sh
taskset -c 6-8 python3 research/pr158-session-g/ts-bind-20261211/static_preflight.py \
  --output "$G_TS_NEW_EXTERNAL_STATIC_RECEIPT"
```

Local formatting used the already installed rustfmt 1.11.0 from Rust 1.100.1
with edition 2024 and `skip_children=true`; no Rust installation was added.
The designated correctness/resource compiler remains 1.100.0. No local build,
service or performance measurement has been run for this candidate.

## Checkpoint

Base and architecture reference are above. Product changes touch only
`crates/nazo-state-server/src/timeseries_cluster.rs`; all remaining additions
are tests, this research record and an incremental source manifest update.
No prior HLL/TopK/packed artifact is reused as evidence for this candidate.
Next: exact candidate publication, ordinary correctness CI, isolated common
parent/candidate probes, actual layout/resource comparison, and A's final
contract/integration review. Until then this remains a candidate.
