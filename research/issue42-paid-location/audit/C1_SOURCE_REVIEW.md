# C1 harness and direct-native source review

Reviewer: `lookup_controls`, 2026-11-29. C1 measured-source freeze:
`4a1eaea9987341888b497be5aafbee671c5c1381`.

## Independence and scope

The reviewer did not write or operate the C1 harness/runner and did not write
the direct-native table. The reviewer **did write the new Box/Arena direct
lookup and narrow-hint APIs**. Therefore this is an independent review of the
harness and direct-native implementation, not an independent review of those
Box/Arena additions. `theory_review` separately reviews their contract.

Reviewed source hashes:

| File | SHA-256 |
| --- | --- |
| `hardware/controls/src/main.rs` | `cdd904f7a1857ed41b26220a54e88651ab4ac1c2a707cdc2d161ceba4271f0dc` |
| `hardware/matrix.py` | `a83a90f792e1641e42e6dec1cfa9c09b8b94ca2200a8c043c9c98999ad74f109` |
| `direct-native/src/map.rs` | `988eed2417ab67c04c3c15a6eafc4ccf1e8db0dc2d2d1deee83c7cba2f9e538f` |
| `direct-native/src/store.rs` | `9334387b1f7eb2d96b7742b5714f4b7799694fbe7f2aa2901a00d159baaab42d` |
| `direct-native/src/durable.rs` | `48cc92b9f8ab6954d4143d3bf0dfee8719893fd2ccc6a0437901cc822f450d7d` |

Direct-native is not part of the C1 measured executable. Its source review does
not supply native-table timing, allocator accounting, or independent execution
of the author's 43 tests. No timing process was launched by this reviewer.

## C1 finding: admitted for its declared exploratory controls

No correctness or measurement blocker was found for the declared C1 workload.
The ordinary variants use the same `BuildHasherDefault<DefaultHasher>`, `u64`
keys/values, shard count, current-state initialization, full exact-key contract
and live native TTL checks. Each ordinary wrapper is equally `inline(never)`.
The selected Box/Arena gates are side-lazy H4 in both old and strengthened
paths; C1 does not silently compare different TTL policies.

All stores start with the same keys `0..n` and value `key+1`, so a miss returning
zero is distinguishable from every live value. C1 is read-only after setup.
Its complete trace checksum is independently computable, not merely compared
between candidate implementations. `check_c1.py` recomputes it and the exact
distinct-key warmup counts after the campaign finishes. This is stronger than
the final aggregate resident count/sum alone, which would not validate arbitrary
mutating workloads.

The runner enumerates 90 ordinary and 120 prepared throughput observations,
including all three repetitions, two sizes and every declared control. The tail
pass enumerates 75 observations at 65,536 keys. Each repetition includes every
case exactly once in a deterministic shuffled order. This balances case counts;
it is not a guarantee of physical isolation or simultaneous paired hardware
conditions. No case is adaptively omitted by its observed result.

### Paid work and warmup

- Ordinary hit/miss/live-TTL reads include key hashing, lock acquisition,
  directory/owner lookup, callback and unlock. RNG/indexing and the equally
  present noinline call also remain in the measured operation.
- `build` times vector allocation and construction of every handle, including
  hashing. Validation by reading all handles occurs after its measured interval.
  It does not time table initialization, key-vector construction or eventual
  vector destruction; it is explicitly a construction suboperation.
- `resolve` creates unresolved handles outside timing, performs no warmup and
  measures exactly one sequential pass over all `n` handles. Its operation count
  is `n`, independently of the general `--ops` value.
- `hot` resolves every handle before the ordinary 10,000-action random warmup;
  every measured handle already has a positive coordinate where that API caches
  one. `partial` performs only that random warmup. Baseline's prepared query
  caches a hash, not a physical coordinate; identical observation traces do not
  turn it into an address-hint API.
- The reported random-warmup coverage is separate from the full pre-resolution
  flag. The old 9,299/65,536 partial-coverage ambiguity is therefore exposed.
- Handle widths and Vec capacities are measured. Their product is requested
  vector element storage, not allocator usable size or total RSS.

### Clocks, counters, and memory

The throughput pass has no per-operation timestamp. The separate closed-loop
tail pass brackets each measured action and keeps clock overhead; its P99.9 is
reported only at 100,000 or more samples. The outer timing loop also pays RNG,
checksum and, in the tail pass, timestamp-vector recording. Tail-pass aggregate
throughput must not replace the no-per-op-clock throughput result. No service
arrival-process claim follows from these operation latencies.

`CLOCK_PROCESS_CPUTIME_ID` brackets the measured loop (plus fixed wall-clock
bracketing overhead). `/proc` usage endpoints are outside it and retain their
separate lower-resolution CPU scope. RSS/PSS endpoints are observations, not
continuous peaks or allocator censuses. Wrapper `wait4` statistics include
initialization/teardown and are not operation-only CPU. The known-PID endpoint
scope avoids claiming the wrapper's unverified process-tree discovery is total
memory. The inherited advisory timing lock serializes cooperating invocations,
not unrelated host workloads. #35 remains unresolved.

### Actual code and remaining attribution boundary

The actual binary exposed all five ordinary wrappers in `nm -C` at review time.
The operator's complete linked-ELF excerpts in `hardware/codegen-c1.json` show
Box-old and Arena-old calling their prepared builders, and the two direct paths
containing hashing, locking, exact lookup and TTL without those builder calls.
The excerpts also show real atomic lock/unlock instructions and native value
loads. The reviewer inspected those source-bound excerpts; a later receipt
audit separately checks the ELF identity.

The binary-bound observation removes the specific temporary-builder ambiguity;
it does not prove an instruction-count, cache-miss or full-engine speedup. Direct
wrappers include more inline hashing code, so their local disassembly length
cannot be compared to the old wrappers without accounting for callees. The
ordinary Baseline remains the actual unchanged Baseline API and also retains a
prepared builder in this build. Any C1 conclusion about intrinsic dictionary
superiority must retain that implementation detail and the measured strong
controls; C1 is primarily a causal test of the requested Box/Arena changes.

## Direct-native source review

The four-slot `Option<Record>` representation has unique owned storage. It
removes the Box/arena directory-to-owner link without adding a registry or
numeric borrowing right. It is a conventional grouped direct-storage control,
not a newly proved globally superior dictionary.

`find` filters candidates, then checks the complete stored hash and `Eq`.
`get` and `resolve` use current bounds/occupancy. `read_direct` holds the shard
guard throughout native TTL and the callback. The prepared coordinate is only a
current-key hint and follows the same full validation after growth or tail-fill.
The coordinate arithmetic is bounded by the actual nonzero cell allocation,
not an untrusted external coordinate.

Native growth allocates all destination vectors before replacing the old
storage. It traverses old cells by mutable reference, transfers each occupied
record with `take`, and calls `place` once per resident. `place` reads the actual
incoming deadline, discovers its actual destination and lowers that destination
gate under the unchanged anchor. There is no hidden cross-cell relocation that
omits this update. This establishes the incoming-gate invariant; it does not
establish that the compiler avoids all wide-record copies.

Removal's tail-fill remains within the same group. Its old conservative lower
bound stays sound, and physical high-word gate fragments do not move with the
replacement fingerprint. The eager variants refresh a removed/extended minimum;
the lazy variants retain possible precision debt until sweep. Growth initializes
new groups at infinity and reconstructs both overflow multiplicities and expiry
evidence. Exact native `Instant` remains the visibility authority even when an
encoded bound is clipped or stale.

Transactions acquire each declared shard once in canonical order and sample one
observation time. The callback runs once before reserve/publication. Capacity
reserve may invalidate old coordinates; each staged change calls `resolve` again
against the original exact key. Earlier same-shard deletion/tail-fill cannot
redirect a later operation to a different resident. Distinct-key validation
prevents one operation from deleting the same key another was promised to renew.
All guards stay held until all changes are applied. Retired values/records are
dropped after guards are released. Native outer addresses may change between
callbacks, as the contract permits; `!Unpin` does not itself create a `Pin`.

The durable wrapper differs from the inherited arena wrapper only in its first
descriptive comment. The new storage therefore preserves the inherited
sync-before-visibility and key-scoped payload-origin interpretation; no coordinate
becomes a durable identity. This review does not certify physical power loss,
unprovided checkpoint/group-commit APIs, or arbitrary historical codec behavior.

### Residual costs that must remain in C2

The direct cell is wider than one cache line, and grows with native inline value
size. Full native bytes can move on insertion, growth, removal and owned return.
Capacity remains allocated after deletion. `storage_stats` correctly labels its
capacity-times-layout sums and excludes nested allocations, allocator slack and
shard controls; it is not an allocator census or atomic concurrent snapshot.
Negative-query metadata stride, large-value relocation, all cleanup and subsequent
TTL scans must remain in the full-path evidence. The source-envelope alternative
in `FOUNDATIONS.md` is not implemented by this exact-incoming source.

## Follow-through

Both complete phases have now passed `check_c1.py`: 210 throughput and 75 latency
rows, all 285 exact read-only trace checksums, 255 warmup coverage checks, 855
operation CPU/throughput arithmetic checks and 75 percentile ordering checks.
Each phase's 38 source bindings match the frozen Git objects. A fresh reviewer
`objdump -d -C` extraction matches all five full operator-recorded wrapper
disassemblies, including both guard atomics and the builder-call distinction.
The actual ELF hash is
`a41a9e8cd41fddfe71f9c11881fc76e2857633fc445f1c56cd0c46fe1b8da639`.

`c1-independent-checks.json` records the audit. The independent JSON/CSV
summaries retain 95 configuration groups and 1,075 metric triplets, each giving
the median and complete min/max across the three retained observations. The
75 original within-run percentile values were not independently reconstructed:
their underlying per-operation vectors were not archived. The audit verifies
sample counts, rank-order consistency and summary arithmetic, not hidden samples.

At 65,536 keys, ordinary throughput medians remain Baseline 30.913 ns, Box direct
55.737 ns and arena direct 57.262 ns. Removing the builders is real code
simplification, but does not remove the ordinary-path deficit. Arena narrow hot
reuse is 24.485 ns versus Box narrow 36.603 ns and Baseline 27.002 ns; that result
remains a prepared-operation result. Tail reversals are retained: arena direct
negative-query P99.9 median 387 ns versus old 265 ns, and Box narrow hot P99.9
median 534 ns versus old 423 ns (one narrow run reaches 11,975 ns at P99.9).

Under the user's corrected priority, the selection criterion is minimum
necessary total cost and performance at equal semantics, not originality.
Retain simple direct lookup and narrow coordinates as strengthened controls;
do not preserve a slower ownership/directory layer merely for its research
lineage. C2 should let the minimal direct-native table and actual Baseline decide
the ordinary path while continuing to charge sparse-expiry and native-lifecycle
costs. C1 alone does not justify selecting a new overall engine.
