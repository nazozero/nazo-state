# C2 allocation/lifetime census source review

Reviewer: `/root/direct_native`. Census author: `/root/lookup_controls`, with
subsequent grouped-Swiss integration. I did not author the census, its allocator
wrapper, phase driver or grouped-Swiss engine. I did author the direct-native
engine and the external byte harness; this review is independent of the census
implementation, not a new independent review of my own engine.

**Accepted for the declared single-thread Linux GNU diagnostic scope.** No
blocking source or accounting error was found. I did not compile or execute a
census test or performance run during this review. The author's smoke results,
actual final release ELFs and the eventual matrix remain separately identified.

## Reviewed source

| File under `hardware/census/` | SHA-256 |
| --- | --- |
| `src/allocation.rs` | `a078405b2be3c6eb967cbf692ff6202b7d422fc08aebcb1720929fa06e914d10` |
| `src/main.rs` including grouped-Swiss adapter | `ffa8249902f91698cbffa2a2de2290e11a55fcec3d608e00381420c84938ccce` |
| `Cargo.toml` | `fa594cc3caa6afa052dd6a7455bae5ef8e9c39d572d3e5df9b2725be2c0bd99b` |

Also read: the README, semantic smoke validator, the public capacity methods
used by the direct and grouped adapters, and the source contracts needed to
interpret constructor, owned removal and final destruction.

## Allocator safety and counting boundary

The counted global allocator forwards the original pointer/Layout to `System`.
Tracking itself uses only statically initialized integer atomics. Allocation
failures increment failure counters without creating a live block. A failed
realloc leaves old requested/usable bytes live. A successful realloc removes
its old API-visible block and adds the replacement; the implementation never
queries a freed old pointer. Deallocation queries usable size while its base
pointer is still live, then releases the counted block and delegates the free.

The requested-byte conservation law is exactly

`live_after = live_before + acquired_delta - released_delta`.

`alloc_calls`, `zeroed_calls` and `realloc_calls` identify distinct GlobalAlloc
entry points. Do not count zeroed allocations twice or treat a realloc as a
zero-cost update. Peak counters describe visible blocks at this interface.
They do not expose System realloc's internal old/new overlap or libc allocations
that bypass the Rust GlobalAlloc wrapper. The source and README state that limit.

`glibc-usable` is restricted at compile time to Linux GNU and implies the counted
feature. It only receives non-null live allocation base pointers from System;
no excess bytes are read or written. The no-interposition premise is explicit.
The current review environment had neither a nonempty `LD_PRELOAD` nor an
`/etc/ld.so.preload` file. Read-only inspection of the existing counted debug
ELF found GNU imports for malloc, calloc, posix_memalign, realloc, free and
malloc_usable_size, and dependencies on libc/libgcc/the dynamic loader. This
supports the scoped runtime premise; it is not a portable allocator ABI proof.

I independently reread the [official Rust Unix allocation source](https://doc.rust-lang.org/src/std/sys/alloc/unix.rs.html)
and [its realloc fallback](https://doc.rust-lang.org/src/std/sys/alloc/mod.rs.html):
ordinary/zeroed/aligned allocation stays in the malloc family, and fallback
reallocation uses the underlying allocation/free functions. These are live
reference sources, not a recovered exact 1.100.0 source tag. The
[Linux man-pages malloc_usable_size contract](https://www.man7.org/linux/man-pages/man3/malloc_usable_size.3.html)
permits diagnostic inspection of the current malloc-family allocation and
does not authorize using allocator slack. The census respects that distinction.

The multiple relaxed atomic fields are observed after synchronous actions in
this one-thread harness. They are not advertised as a linearizable concurrent
census. Counter saturation is not approached by the declared bounded campaigns.

## Phase accounting and native lifetime

The before-process observation completes before the allocator snapshot and
timer; after-process observation starts after the ending allocator snapshot.
Procfs's own allocation work is therefore outside each phase's allocator delta.
Sample validation, public capacity observation and output serialization are
also outside. Six fixed stack-held phase records avoid an expanding trace log
inside the measured intervals. Process CPU uses CLOCK_PROCESS_CPUTIME_ID,
separate from the procfs endpoints.

Both binaries use the same non-Clone Native wrapper, identity checks, black-box
barriers and real Drop counter. The plain binary removes allocation counters,
not the native-lifetime instrumentation. Initial insertion, a second growing
batch, removal/destruction of all returned objects and release of the empty
retained table are all separate paid intervals. The payload's owned buffer is
destroyed before the action finishes, so its free is included in removal's
allocator delta. Native Drop totals alone would not prove that; here the
allocator snapshots supply the separate observation.

Every removed object's full logical identity is checked. Five declared live
keys receive complete payload-byte checks at insertion endpoints, and one
negative lookup is checked. That is sample payload validation, not verification
of every stored byte at those endpoints. The complete native engine tests
remain the separate broader payload-correctness evidence. Actual linked-code
inspection is still needed to ensure the intended inline storage/copies and
black-box barriers survive optimization in the two release artifacts.

## Interpretation limits

- Requested bytes, GNU usable bytes, reported container capacities and RSS/PSS
  are four different observations. None substitutes for another.
- Baseline process/runtime/argument storage is already live before Store
  construction. Store retention uses per-process baseline subtraction. A
  nonzero final residual must be reported, not removed from the data.
- Direct-native capacities are Vec element-layout capacities. Grouped-Swiss
  `cell_capacity` is summed insertion capacity; its allocation bytes come from
  HashTable's allocation-size API and include the actual table layout. Do not
  multiply its insertion capacity by Record size and call that allocated bytes.
- Counted timings are instrumentation diagnostics. Engine timing comparisons
  use the separately bound plain-System artifact with the same native wrapper.
- The zero-capacity construction and second batch deliberately include actual
  capacity evolution. These are not fixed-capacity steady-state timings.
- No physical-host/PMU, arbitrary allocator, concurrency or durability claim
  follows from this source review. All observations and final release binary
  identities still require the declared source-bound numerical audit.

## Subsequent matrix/plan static review

I independently read the later runner and plan, without importing/executing the
runner, compiling, testing or launching measurement. No blocking issue was found
for the declared campaign.

| File under `hardware/` | SHA-256 |
| --- | --- |
| `census_matrix.py` | `573731b2f2650fe383a6fae07b73911553798cdfb1888a44d6603b120dd93b86` |
| `C2_CENSUS_PLAN.md` | `ebd49cc09055d5c749c37ad8c7bfa3fe57aa7dd579314409bffc478d23dd05c8` |

The case product contains five engines and five declared shape/size pairs:
25 configurations, three plain repeats (75 rows) and one counted diagnostic
repeat (25 rows). All six phase records survive in each compact observation.
Separate target directories and allocator-mode checks distinguish the two
artifacts. The exact compiler, feature build, environment, sources, runner,
wrapper and actual ELF are recorded. Source paths must be committed; the
wrapper observes all expected source and ELF hashes before and after each
process, and the runner checks these against its snapshot. Empty output and
receipt directories prevent overwriting an earlier campaign.

The Python validator derives all declared phase operations, resident counts,
birth/drop transitions, sample identities and the total owned-removal identity
checksum. It checks monotonic allocator counters, requested-byte conservation,
reset peak endpoints, usable/requested bounds, and zero phase allocation
failures. Retained grouped backing bytes are checked without incorrectly
requiring HashTable insertion capacity to stay unchanged. Post-drop residuals
are retained, not forced to zero. Failed observations are written before stop;
only a fully completed campaign receives final binding verification.

These checks are acceptance gates in the authored runner. They are not a
substitute for the independent post-campaign source/ELF and numerical audit.
The plan correctly declines per-operation tail estimates from six phase totals
and does not use counted timings as engine speed evidence.
