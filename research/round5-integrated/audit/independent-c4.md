# Independent C4 gate implementation and full-path review

This follows the independently reviewed proposal in
`observation-gate-review.md`. The reviewer did not author the C4 cell,
RegionMap policy, Store propagation, or DurableStore implementation. The
reviewer authored the independent tests identified below. No hardware timing
was performed by this reviewer.

Reviewed working-source SHA-256 bindings, relative to `prototype/`:

| File | SHA-256 |
|---|---|
| `src/joint_cell.rs` | `5c05cd21dbdc03dc6a83f026615260615f6a0424e7526fcd8c1493a72bf37498` |
| `src/map.rs` | `ae5537daa27a18d740321b969385d8ea4f8b957a0e92559cad88fff5fb5268cd` |
| `src/store.rs` | `4d4ace7356dbefd8589b38e9e7dd861e62441ddba2298ffb8e9b6c0af62cb6cc` |
| `src/durable.rs` | `0a3c047748e3cdf087090f08facf379aa3dbb3af13f3f2b77639988d29443339` |
| `tests/gate_audit.rs` | `f02427ce60a2067c205662910e7baf07bf377c43edc8f350c8b6f95002827d51` |
| `tests/support/gate_map_checks.rs` | `8433ea3bb51a0f4a31e6c011d9d1ca79bd379a4bdf36d68dc2122623b476dddb` |
| `tests/durable_audit.rs` | `9b9b15376259ac856a38ddfecaab02e28a49cd60beda15efb98406cd58c3a427` |

The final binding above follows the implementation author's rustfmt pass and
replacement of Map's duplicated infinity constant with an import of the same
cell constant. The reviewer reread the final Map and checked the Store and
DurableStore diff: the guarded operation bodies are unchanged, generic H
propagation is complete, and the shared constant retains `(1u64 << 63)-1`.
Cell and independent test bytes are unchanged. The selected test execution
below preceded this formatting/shared-constant cleanup; no additional test
or build was run by the reviewer for that source-only rebind.

The predecessor measured-source checkpoint is C3
`f55434da87400b255d91ad5ab5f4a2f4d4aa5c6d`. C4 adds four matched modes:

| HORIZON | Storage | Update policy |
|---|---|---|
| 1 | Four inline high-word fragments | Exact encoded minimum |
| 2 | Four inline high-word fragments | Conservative lower bound |
| 3 | Side array | Exact encoded minimum |
| 4 | Side array | Conservative lower bound |

All four retain 48-bit inline fingerprints, complete native hashes and keys,
the same anchored time encoding, and the same authoritative fallback scan.

## 1. Implementation invariant

The encoded finite time is capped at `2^63-2`; infinity alone is `2^63-1`.
Checked subtraction maps pre-anchor values to zero. This is the monotone
encoding required by the proof. Its result is used only as a rejection gate;
every selected cell compares actual native deadlines against the sweep's
actual Instant.

The inline layout treats the high 16 bits of each word as a fragment at a
fixed physical address. Owner insertion and tail movement copy only the low
48 fingerprint bits. The continuation bit remains bit 63 of word 3, outside
the 63-bit gate. Changing it leaves the gate unchanged. Side-array modes use
the same fingerprint layout but obtain the gate from the side array.

After every complete published map operation, the gate is at most the encoded
native minimum. Eager modes maintain equality. Insertion lowers the gate
directly. Lazy replacement/renewal lowers it when necessary and never requires
an old deadline load solely for upward repair. Eager replacement/renewal
refreshes only if the old encoded deadline could have been the minimum and
the new encoding is later. Equal encodings need no repair, including clipped
native times. Ordinary deletion refreshes an eager gate only when the removed
finite deadline attains its encoded minimum.

Growth replaces all gate storage and rebuilds it from surviving native Records
under the existing anchor. It transfers Boxes without moving their pointees.
Recovered stores create a new runtime anchor and reconstruct all physical
metadata from the logical replay result; neither addresses nor encoded gates
become durable identities.

## 2. Actual sweep and the competent eager control

`sweep_gated` uses `time < gate` as its strict skip condition. It reduces all
unscanned finite gate values before converting only their minimum into one
native wake Instant. Infinity contributes no wake. Checked-add failure falls
back to the current observation time, which may cause extra work but cannot
postpone a due resident.

A selected cell repeatedly checks actual resident deadlines and removes one
due owner at a time. Tail movements require restarting the search. The final
pass that finds no due owner also computes the exact native survivor minimum;
this same pass supplies both the repaired cell gate and the shard wake hint.
The native minimum is therefore not reconstructed by a redundant second pass.

Internal deletion calls `remove_inner(..., false)`, deferring eager gate repair
until the complete selected-cell scan ends. The region guard remains held,
no callback or lookup consumes that temporarily stale gate, and deletion can
only leave a smaller conservative bound. One final reset restores the eager
equality before publication. This is a sound bulk transition and avoids
artificially charging the eager control for repeated internal repairs.

Deleting an overflow resident can change a previously visited cell's routing
continuation bit. It cannot change that previous cell's membership, gate or
deadline contribution. Consequently the already accumulated wake bound remains
valid. Earlier later operations still lower the shard hint through
`note_expiry` before their region guard is released.

## 3. Independent deterministic-time checks

`prototype/tests/support/gate_map_checks.rs` is included as a child of the real
map module. It sets a private anchor before inserting any records; it does
not expose a test clock through the public API or substitute a simulated map.
Five tests cover all four policies where applicable:

1. Finite time remains below infinity at anchor, one-nanosecond steps, both
   sides of the finite cap, and a `u64::MAX`-nanosecond offset. The tested
   platform represented all these Instants; no boundary case was skipped.
2. A deadline is retained immediately before equality and removed exactly at
   equality. An infinite survivor schedules no finite wake.
3. Pre-anchor and saturated equal encodings select a fallback scan, which
   preserves an actually future native deadline and removes it only at its
   actual boundary. The resulting wake is the actual survivor deadline.
4. In an injective unclipped fixture, each last-minimum extension/removal can
   produce one lazy false scan. Its refresh prevents another scan before the
   next invalidation. An earlier renewal lowers both the gate and shard hint.
5. Several invalidations can be repaired by one observation. The next unchanged
   observation skips. This checks coalescing rather than assuming one repair
   per mutation.

The last two cases exercise the restricted charging theorem. They do not
extend that amortized claim to clipped times, arbitrary scheduling, allocation
cost, or the complete future-state quotient.

## 4. Independent public native and persistent operations

`prototype/tests/gate_audit.rs` supplies three tests, each executing H=1,2,3,4:

* A 10,000-step trace per mode compares the public Store with a separate
  BTreeMap of resident values and deadlines: 40,000 mode-specific operation
  executions of the same controlled logical trace. It covers replacement,
  conditional insertion, removal, renewal, sweep, prepared reads, and
  three-key transactions. Keys have no Ord/Clone implementation. All low
  48 fingerprint bits collide; separate keys also repeat complete hashes.
  Non-Clone payload construction and destruction totals must agree.
* A scripted native lifecycle exercises callback panic before publication,
  same-cell transaction movement, expired-renewal rejection, overflow/growth,
  full-hash collision, and owned removal. Surviving native Record and nested
  buffer addresses remain stable. The owned return retains the original
  nested buffer. All 98 constructed values are destroyed exactly once per mode.
* Two writer threads each perform 250 paired cross-region transactions while
  the main thread performs 500 transaction snapshots. Every observed pair is
  equal; later expiry sweeps remove precisely the intended regions' values.
  This is bounded scheduling evidence, not an exhaustive concurrency proof.

The sixth `prototype/tests/durable_audit.rs` test runs all four modes against
real journal files. An explicit historical fixture renews an origin beyond
its old deadline and replaces another immortal value with an expired one.
Recovery materializes only the final live origin. Subsequent renewal writes
no payload serialization, a transaction serializes only its newly supplied
payload, an expired value cannot be renewed, sweep removes it, owned removal
is persisted, and reopening rebuilds the gates with exactly one final payload
decode. Separate counters avoid interference with the preexisting codec test.

This is actual file recovery and sync-path execution. It is not a new power-
loss experiment or an independent hardware durability proof.

## 5. Executed verification and finding

Executed with Rust 1.100.0 / Edition 2024 after C3 measurement ended:

```sh
/home/agent/.cargo/bin/cargo +1.100.0 test \
  --manifest-path research/round5-integrated/prototype/Cargo.toml \
  --all-features --lib --test gate_audit --test durable_audit
/home/agent/.cargo/bin/cargo +1.100.0 clippy \
  --manifest-path research/round5-integrated/prototype/Cargo.toml \
  --all-features --lib --test gate_audit --test durable_audit -- -D warnings
```

The selected bundle passed 38 unit tests, six durable-audit tests, and three
gate-audit tests: 47 passing tests. The baseline journal's subprocess helper
remains intentionally ignored as a direct test; its calling process-kill test
passed. Focused strict Clippy passed. Earlier C3 `semantic_audit` checks are
separate evidence and are not counted again in these 47 passes.

**Finding: no correctness blocker found in the reviewed C4 implementation
under the declared guarded contract.** The cell author's metadata checks and
the main implementation author's checks remain separately attributed. None
of these functional results establish a timing win, a global originality
claim, or authority to merge main without the required independent review.
`SweepStats.examined` and `cells_due` remain differing cost observations; exact
functional state and removed-record counts are the semantic comparison.

## 6. Integration boundary: FnOnce retries do not freeze TTL

The later fixed P source `952fc56362fba0abbf2261f271c47c6ad1fcaac6` supports
conditional immutable-root publication and delayed owned return. A proposed
future optimization would hold declared key reservations, run a FnOnce closure
once, and rebase its staged delta after only disjoint writers change the root.
That proposal is not implemented by C4 and has an additional time obligation.

Let a key expire at 10. The callback observes it live at 5 and stages renewal
to 20. While publication is paused, an unlocked immutable read completes at
11 and reports absence. Publication occurs at 12 and renewal reports success.
No linearization point matches the current live-renewal contract: ordering
renewal before that read requires the read to see the extension; ordering it
after the read requires expired renewal to fail. Writer reservations alone
do not exclude this time-driven observation change.

The restricted rebase argument needs stable observation predicates, read
admission/helping, or a different explicit snapshot/conflict contract. It also
needs private payloads retained across losing CAS attempts and a fresh current
root receiving only the delta; restoring an old whole directory would erase
disjoint commits. The full derivation and latest P distinctions are in
`../visibility-review.md` §11. C4 retains region-protected reads, so its writer
guard prevents the intervening read in this counterexample. This is a boundary
on a future composition, not a defect in the reviewed gate implementation.
