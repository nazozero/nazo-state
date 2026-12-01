# Lazy native transaction clock: implementation handoff

- Baseline: `af3f425c13d345e168eddb91dec60ee53baee237`.
- Commit: `352140a095a9ea7e0bea85356b6a6bca3704480e`.
- Branch: `research/42-lazy-transaction-clock`.
- Worktree: `/workspace/scratch/47458dd4d978/lazy-transaction-clock`, clean at handoff.
- Only file changed: `src/store.rs`.
- SHA-256: `08a7a773cfdcf80715d0385962c6bc7a077ed01e5281b3f614d3532dc18e503e`.

## Source-proven deletion

Baseline `Store::transact` reads `Instant::now()` for every transaction after
acquiring its guards, even when the key array is empty, every key is absent, or
every existing record has no deadline. The candidate initializes a stack-local
`Option<Instant>` to None after index lookup, then passes it by mutable reference
to `Record::at`. That helper only calls `get_or_insert_with(Instant::now)` inside
the existing Some(deadline) branch. The first timed resident obtains the time;
all subsequent timed residents use exactly the same Instant. Untimed residents
never fill the Option. There is no new record/store field, pre-scan, guard,
atomic, allocation, queue, clock factory, or additional dependency.

`Record::at<'a>(&'a self, now: &mut Option<Instant>) -> Option<EntryRef<'a,V>>`
explicitly binds returned native references to the record, not the temporary
mutable borrow of the clock. All transaction guards remain held before, during
and after observation, callback, commit and publication, exactly as before.
An exclusive deadline remains live only when the common snapshot is strictly
less than the deadline; equality remains expired.

## Time semantics

The common logical observation point moves from before all bucket lookups to
the first TTL-bearing resident during entry construction. It remains within
the protected transaction observation interval. Earlier untimed observations
have no time-dependent result, and every timed observation shares that one
point. This is a legal shift of observation time; it is **not** a promise that
baseline and candidate return byte-for-byte identical answers for every real
schedule whose deadline is crossed between those points.

The candidate stands alone on af3f425. It does not include the earlier durable
encoding-clock patch, the reader candidate, P2, S4, or A2.

## Validation

Pinned Rust 1.100.0 / Edition 2024, offline dependencies. Environment uses the
installed `/workspace/scratch/f24e11454917/toolchain/{rustup,cargo}` and target
`/workspace/scratch/47458dd4d978/lazy-transaction-target`.

| Command | Outcome |
|---|---|
| `cargo test --offline --all-features` | 83 passed, 0 failed, 5 existing ignored entries |
| `cargo test --offline --no-default-features` | 44 passed, 0 failed, 0 ignored |
| `cargo clippy --offline --all-features --all-targets -- -D warnings` | Passed |
| `cargo fmt --all -- --check` | Passed |
| `git diff --check` | Passed |

All gates passed on their first attempted run. Complete captured command logs
and machine-readable counts are in
`/workspace/scratch/47458dd4d978/lazy-transaction-clock-validation/summary.json`
and the adjacent named logs.

Two new directed tests verify (1) untimed records leave an uninitialized clock
empty, preserve an existing snapshot, and return a reference independent of
the clock borrow; (2) the first timed record initializes a valid sample and
subsequent records retain one supplied snapshot, including exact-boundary and
already-expired relative-to-current-time cases. Existing model, lifecycle,
transaction, TTL, failure and persistence suites passed. The 5 ignored entries
remain existing subprocess/external acceptance entry points, not a claim that
every external acceptance gate has run.

No performance workload was run by this implementation task. The independent
P2 audit task received the frozen commit and file hash to build a new controlled
same-process A/B/A-A caller; any gain or regression must be reported from that
new evidence rather than inferred from the removed clock read.
