# Actual C2 normal ELF: release-order and lifecycle admission

The normal three-control ELF implements the requested release direction on both
successful candidate exits. All three native payload specializations contain
the reverse loop, including the all-Keep path. The full engine tests and the
three-control tiny admission passed. This review was performed by the author of
the isolated control; it is not an independent review or a performance result.

## Binding and scope

- Binary: `research/33-full-engine-round8/unlock-order/bin/bench-unlock-order-normal`.
- SHA-256: `be5755e312870405415326c950c9d607d2e842163403372cbb7bddfcd89dfb81`.
- Harness features: `[]`; no census or phases instrumentation.
- Rust: 1.100.0, commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5.
- Plan SHA-256: `027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91`.
- Complete source/command/test binding: `BUILD.json`; raw historical execution
  receipt: `BUILD_TEST_RECEIPT.json`.

The implementation was prepared from worktree/source base
`68c0777e523d7790cf0be2b379184b6be9d8baa6`. The new C2 files did not exist at that
commit. Its name is provenance for the source construction, not the identity of
the compiled C2 source. The actual input bytes are separately SHA-256 bound.
Cargo's saved dependency file lists the candidate `lib.rs` and `store.rs` plus
the harness `main.rs`, `baseline.rs` and `retirement.rs`; it does not list the
optional phases module. A later commit-to-blob binding can be added separately
without changing the historical build receipt.

The harness implements pair updates, atomic pair reads, and transactional churn
in the same `Native::pair` method, with `read` and `churn` branch arguments. Thus
the nine inspected specializations cover all native transaction operations in
the frozen panel, not an unrelated microkernel.

## Observed release instructions

The table gives the `lock xadd -8` instruction within each candidate release
loop. `addr2line -afiC` maps the first column to `engine/src/store.rs:451` and the
second to `:517`. These are respectively the all-Keep explicit `drop(guard)` and
the post-publication explicit `drop(guard)`.

| Payload | All-Keep release | Published-change release | Loop direction |
|---|---|---|---|
| Scalar | `0x12e51b` | `0x12ec2b` | guard pointer decreases by 16 bytes |
| Native Vec | `0x12ff9b` | `0x13074b` | guard pointer decreases by 16 bytes |
| Inline4096 | `0x12ca4b` | `0x12d29b` | guard pointer decreases by 16 bytes |

For example, candidate Vec computes `data + len*16 - 16`, loads the guard pointer
from offset 8, performs the release atomic, and advances by `-16`. The slow path
calls the unchanged `parking_lot::RawRwLock::unlock_exclusive_or_upgradable_slow`
at `0x11e860`, then returns to that decrement. This is actual generated reverse
iteration, not an inference from Vec's undocumented destructor order.

Both controls instead call the common guard Vec destructor at `0xe80f0`. Its
first guard load is `data + 8` at `0xe8120`; the release atomic is `0xe812c` and
the loop advances by `+16` at `0xe8135`. The normal callsites are:

| Control/payload | All-Keep call | Publication call |
|---|---|---|
| F7 scalar | `0x123c38` | `0x124431` |
| F7 Vec | `0x12577f` | `0x125ffa` |
| F7 inline | `0x122169` | `0x122ab8` |
| Retirement scalar | `0x129230` | `0x1298b3` |
| Retirement Vec | `0x12abb3` | `0x12b2b7` |
| Retirement inline | `0x12788d` | `0x12805e` |

The linker shares identical drop helper code across types. The helper's retained
demangled label mentions the candidate table type, but its observed callers above
are in the baseline/retirement functions. The address and call edges, rather
than that retained label alone, establish the controls' behavior.

## Container and old-value cleanup

After each successful reverse loop the candidate sets the IntoIter end pointer
equal to its start pointer and calls `0xe8ca0`, the Rev/IntoIter destructor. On
this normal exhausted-iterator path its element count is zero, so it directly
reclaims the allocation via `free` at `0xe8d0f`. There is no second unlock pass.
The helper retains forward cleanup for any remaining elements on exceptional
paths; it is not itself a universal reverse-drop abstraction.

In candidate Vec publication, the exact order is:

1. `0x13074b` releases each guard in the descending loop, completing at `0x130767`.
2. `0x130774` reclaims the exhausted guard iterator/container.
3. `0x13079c` and `0x1307b7` conditionally free the old replaced payloads held by
   the `changes` array; both map to Store line 519, `drop(changes)`.
4. `0x1307f3` conditionally frees retired-record payloads and `0x130800` reclaims
   their container; these map to line 520, `drop(retired_records)`.
5. The function returns at `0x13082b`.

All-Keep exits through the corresponding completed reverse loop and container
drop at `0x130812`, then the same return. The engine's blocking-Drop test also
passed in debug and release: another complete two-shard transaction can proceed
while an old payload's destructor is blocked, and the original call still waits
for that destructor before returning.

The unchanged exception boundary is visible as well. Candidate Vec contains
forward Vec cleanup release atomics at `0x130c1c` and `0x130c63`, mapped to the
end of `transact` (Store line 522). This does not contradict the normal-success
control. Commit-error and callback-panic owner contracts were exercised by the
complete engine suite, but the infallible public native harness does not create
a new commit-failure timing path.

## Full native payload work remains

The new ELF retains full 4096-byte initialization and data-copy operations in
all three inline specializations. In the candidate pair-write branch, two
4096-byte `memset` calls at `0x12c947` and `0x12c958` map to the two `V::new`
constructions in the callback. Its churn branch has the corresponding 4096-byte
initialization at `0x12c884`. Candidate publication contains the full native
copy/swap/record handling paths before the reverse unlock.

This is sufficient to reject the claim that the large-payload case became only
a scalar update. It does not assign a fixed number of old-array byte moves to
every path: NativeInline has no custom Drop, and optimized dead stores/moves can
differ by control and branch. The report must use the actual full-path result,
not an assumed 4 KiB retirement-copy cost or a hardware cache-traffic estimate.

The emitted pair function sizes also change; reverse release adds normal loop
and cleanup code and is not a free instruction-layout transformation:

| Payload | F7 bytes | Retirement bytes | Candidate bytes |
|---|---:|---:|---:|
| Scalar | 4,001 | 3,729 | 4,020 |
| Vec | 5,597 | 4,892 | 5,497 |
| Inline4096 | 4,771 | 4,800 | 5,104 |

## What this admission establishes

The complete engine passed 59 ordinary tests and two documentation tests with
all features. The three existing crash-worker entrypoints remain marked ignored
in the parent runner; their parent crash tests passed. Four targeted retirement
and lifecycle integration tests also passed in release. Both fmt checks and
strict all-features/all-targets Clippy passed after the preserved format-only
revision. Fifteen tiny smokes covered all three aliases, pure Keep/pure writes,
same-shard-pair/disjoint routing, transactional churn and inline4096, totaling
2,700 timed operations plus 27,000 existing read-only warmup operations.

Every smoke's final-state oracle passed, and every child inherited CPUs 0–8 from
the unpinned validation controller before pinning its coordinator/workers. All
reported affinity pins succeeded. Normal output had census/phases null. These
small counts are correctness admission only; their timing numbers must not be
used as performance evidence.

Static order and correctness do not establish how often the old same-pair
second-lock window occurred, whether it actually parked, or a throughput/tail
benefit. A high-shard point writer or another overlapping transaction can still
occupy the higher shard between reverse releases. Error/panic cleanup is outside
this control's reverse-order scope. The frozen 144-process panel, if run by the
parent, must keep every control and adverse outcome and use only this same ELF
for its three direct comparisons.

### Evidence files

`elf-symbols.txt`, the nine `elf-02` through `elf-10` complete function dumps,
`elf-00-e80f0.asm`, `elf-extra-e8ca0.asm`, `elf-release-source-lines.txt` and
`elf-cleanup-and-inline-source-lines.txt` preserve the address and source
evidence. The raw test/smoke logs and commands remain beside `BUILD.json`.
