# Independent native map source review

Reviewer: compatibility agent, separate from the implementation author. This
reviewer wrote `prototype/src/tests.rs`; the test suite is an independent
semantic check, not an independent audit of its own fixture code.

Reviewed source SHA-256:

* `prototype/src/lib.rs`:
  `a45d7b86dcd89ef4563c17d197534a06bd34e369e8f677941dee59256702e8ce`
* `prototype/src/tests.rs`:
  `5a0d01608ebf8fe4ea6f8d3a1c45eb361c91503dfa5f12b8e2120a1dd6444e0d`

Final pre-timing source revision, independently read before timing:
`lib.rs` SHA-256
`51ccd35b8fd377709d71d493585ae91c03d197ba62bf3b7ee48aa2ac4aba4ec2`.
It adds `Stats.source_index_routes` on shrink, clarifies that
`survivor_moves` counts spill promotions, and replaces the uniform allocator's
cursor/16-list search with a genuine single free list. `add_slab`, `insert` and
`remove` are consistently specialized by the same compile-time color mode;
MODE3 initializes, pops and returns every vacant slot through `free[0]`. Other
heads remain unused. Colored modes retain their original per-class lists.
The raw ownership/lifetime argument is unchanged, and the uniform control now
pays no color selection scan. The ten-test run below remains bound to the
earlier source; the author reports a fresh 14-test all-target and strict-Clippy
gate for this final source at R1 `5575bf466b2b881b73a3c68fa10bf8bc731d0d5a`.
No additional compile was run by this reviewer during the timing window.

## Result and semantic contract

No remaining correctness blocker was found for this **sequential exclusive
mutation / ordinary borrowed lookup** prototype at the reviewed source. This
is code inspection plus finite debug tests, not Miri, a formal Rust proof,
adversarial allocator verification or a concurrent reclamation result.

Non-Clone values do not inherently require fixed addresses. Ordinary Rust
collections may move their elements when no borrow or Pin contract forbids it.
The inline Swiss control is valid for this ordinary contract; it must not be
excluded for failing an additional stability property of the candidate. The
test uses a genuinely `!Unpin` value containing `PhantomPinned` as well as a
non-Clone destructor ledger. It takes an ordinary borrow, ends it, then grows,
shrinks and removes the value. No `Pin` is ever created or promised.

The candidate's stable native addresses are an extra observed property. P-style
retained permissions would make slot stability/reuse an additional requirement,
but P and TTL are not implemented by this sequential map. No permanent raw
handle, old-incarnation guarantee, runtime independence result beyond the code,
or multiwriter progress claim is inferred.

## Source paths inspected

1. **Allocation and slot initialization.** Node's hash and next fields make
   the envelope nonzero even for zero-sized K/V. The power-of-two stride is
   at least size and alignment. The slab Layout covers 512 strides with an
   alignment of 16 strides, and checked arithmetic precedes allocation. Slab
   bookkeeping reserves before acquiring raw allocation ownership. Vacant
   slots contain an initialized `Option<NonNull<Node>>`; insertion removes the
   free link before writing exactly one live Node. Color is obtained from the
   original pointer's address, while dereferences retain its provenance.
2. **Exact lookup and negative termination.** Every nonzero tag has the high
   bit set, separating vacancy zero. SSE2 loads remain inside the initialized
   32-byte tag array. Candidate bits occur in pairs; clearing the pair leaves
   each selected slot exactly once. Hash equality is only a filter: complete
   K equality is still required, and spill traversal is exact. The spill list
   ends at None, so full-hash collisions remain correct rather than silently
   overflowing a probabilistic fixed capacity.
3. **Unique owner transfers.** A Node is owned by exactly one main slot or one
   acyclic spill list. Main removal unlinks the selected owner, optionally
   promotes one distinct spill owner and clears that promoted owner's link.
   Spill removal patches its predecessor/head before returning the removed
   Node to the allocator. `ptr::read` moves K/V out before the free-list link
   overwrites the vacant slot. No slab interior pointer becomes a `Box`.
4. **Capacity transformations.** New directory allocation completes before
   replacing the old directory. Owners are drained in place. A main address
   projection is used only while old bits are at/above the fixed origin and
   new bits remain inside its four-bit window; later growth reads cached hash.
   Shrink uses the old group's prefix. Explicit route bits move with their
   owners; spilled records explicitly pay cached-hash/next access. Existing
   native Nodes remain in their original slots. No user Hash/Eq runs inside
   the rebuild, so user callbacks cannot interrupt this raw ownership transfer.
5. **Borrowing and reuse.** Public lookup returns `&V` tied to `&self`; mutation
   requires `&mut self`. Slot reuse is therefore permitted only after safe
   map borrows have ended. Class bits are unrelated to generations. No unsafe
   Send/Sync implementation is introduced. This evidence does not authorize a
   future concurrent version to overwrite a still-protected slot.
6. **Destruction.** The final source uses a no-allocation DrainGuard. Main and
   spill ownership is removed before each native destructor call. If one
   destructor unwinds, the guard visits only the remaining owners before the
   Arena field frees its original slabs. A second destructor panic can abort
   in the ordinary Rust manner. Whole-slab deallocation uses the same Layout
   as allocation; raw pointer directory vectors do not free native Nodes.

## Findings resolved before this source

The first implementation freed the Arena after a native destructor panic
without running destructors for all remaining owners. This lost the candidate's
exact cleanup property. The author added the DrainGuard and the one-panic
ledger test passes. It is a resource/destructor correctness fix, not a claim
that every leak would itself constitute Rust undefined behavior.

The first color decoder divided by a runtime stride field. This was an
avoidable implementation concern, not an algorithmic lower bound. The source
now stores `stride_shift` and decodes with a shift. Actual optimized machine
code and performance remain separate gates owned by the main experiment.

## Executed semantic tests

Rust **1.100.0**, Edition **2024**:

```
cargo test --lib --offline
```

Ten tests passed, zero failed/ignored. This final debug run used the source
hashes above. The independent suite covers:

* Four modes, each with 1,024 initial arbitrary byte-key inserts followed by
  12,000 deterministic differential actions against `std::collections::HashMap`,
  repeated reserve/shrink, full final comparison and owned removal.
* Four modes, each with 8,192 delete/fresh-key insert cycles at a fixed 512-key
  live set, including growth/shrink. These are new identities, not merely
  value replacement or immediate reinsertion of one unchanged key.
* Four modes with 48 and 128 distinct arbitrary keys sharing the entire hash,
  both main and spill deletions, promotion, reserve/shrink and reinsert.
* Non-Clone ownership, replacement, owned return, exact once-only Drop counts,
  and the candidate's additional address-stability property.
* 256-byte-aligned native values with a 4,097-byte payload.
* User Hash/Eq panic before mutation, and representation-only reserve/shrink
  while those hooks are configured to panic.
* A 33-key single-color population: colored allocation obtains two real slabs,
  whereas uniform allocation obtains one; the colored high-water capacity
  remains after deletion and directory shrink.
* The actual 64-byte header and 192-byte Tile layout on the exercised 64-bit
  target, including owner offset 64 and alignment 64.
* One native Drop panic followed by cleanup of every remaining owner.
* Inline Swiss borrowing a non-Clone, `!Unpin` native value and safely moving it
  after that ordinary borrow ends.

The 48,000 randomized actions and 32,768 churn cycles are counts from four
deterministic fixtures, not an exhaustive proof of arbitrary traces. No timing
was collected by this reviewer. Release tests, strict Clippy and actual-ELF
checks should be recorded by the main runner when its final source is frozen.

## Measurement interpretation

`Footprint.arena_bytes` counts slab payload allocations, and
`Footprint.directory_bytes` counts the Tile Vec backing capacity. These are
useful exact structural counts, not total allocator bytes or process RSS/PSS:
the slab-index Vec backing, map/free-list headers, allocator bookkeeping and
nested native allocations are separate. Similarly, routing counters describe
logical code events and do not measure physical cache misses or DRAM traffic.

The highest-level acceptance criterion is the user's latest direction: the
shortest correct complete path with the best actual cost. If the address-class
scheme fails against inline Swiss or the equal-semantics explicit control,
stable addresses or novelty must not be substituted for a performance result.

## Benchmark and census source follow-up

Read, without running another compile or timing job:

* `src/bin/bench.rs` SHA-256
  `aead8db249f02e7568f014fb03444a18fc0273fdf32993909abfdbb0b221931d`.
* `src/bin/census.rs` SHA-256
  `c15bceb9952ad2bc38aaa91f4f79a6c18e5a6a08e959741ce48f32f55d87d03a`.

The staged key/value setup is outside the interval for all controls, while
actual table/Node/slab allocation and removal are inside their operation. All
hits consume the 32-byte value's identity, successor and both payload words.
Dependent reads follow a full permutation cycle, and pass counts round to
complete cycles. Churn replaces every identity with a previously unused key on
each pass; the next pass removes exactly that new identity. Expected checksums
come from the declared trace, with exact-set assertions after mutations.

Swiss reserve requests use `total - current_len`, matching the candidate's
documented total-capacity API. Post-resize lookup costs are included, and shrink
queries distinguish survivors from formerly resident removed keys. Baseline
has no reserve/shrink API, so those phases are omitted rather than assigned
zero cost. Its lock/TTL implementation costs still differ from a sequential
dictionary and remain whole-engine context, not a locator-only comparison.

The census uses the same mixed u64 keys and constant-hash input as the timed
adapter. Census values have the same 32-byte size but no read-dependency payload,
and it executes selected build/reserve/shrink/collision histories; it is not
the timed churn/read trace and measures no hardware events. Its separate
instrumentation cannot be used as proof of cache misses avoided.

No semantic/fairness blocker was found in these inspected paths. Actual timing
acceptance, round ordering, raw summaries and ELF instruction inspection remain
separate evidence and should not be attributed to this source review.

## Independent mathematical cross-review

The theory agent authored `ADDRESS_OBSERVATION.md`, `ROBUST_OBSERVATIONS.md`
and `SEMANTICS_AND_COST.md`; this reviewer did not author those files. Read all
three and checked the central claims:

* The aligned stride proof extracts exactly four frozen hash bits; the stated
  native-hash fallback and independent-tag conditions avoid unlimited-growth
  extrapolation.
* The class capacity theorem is a current population bound, while the exact
  grow-only slab formula takes a maximum over the entire allocation history.
  Those are correctly distinguished, and the single-color and fragmented
  surviving-slab examples are valid.
* The common-witness intersection and high-order hidden-world obstruction hold
  for the declared observation and witness sets. The set-cover message bound
  concerns an ideal observer, not a free physical encoder.
* Robust Hall applies when the complete endpoint constraints are exactly
  per-owner eligibility plus common capacities, with no additional coupled
  movement/parity/ordering constraint. This premise must remain explicit.
* The route-copy budget assumes at least one permitted support copy; a hidden
  state with no legal witness cannot be repaired merely by observing it more
  accurately. These minor domain clarifications were sent to the theory author.
* Native ownership/borrowing is correctly distinguished from Pin and stable
  physical addresses. None of the mathematical statements is a universal
  CPU lower bound or a reason to retain slower machinery.

No blocker in the scoped positive conclusions was found. Primary-source
antecedents remain mandatory: LowFat already uses real allocation placement to
encode metadata, and TPHT already uses pointer/address information, compact
allocation and cache-line lookup. No global originality finding follows.
