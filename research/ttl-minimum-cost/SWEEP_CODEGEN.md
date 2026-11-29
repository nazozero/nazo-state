# C1 sweep code-generation investigation

> Frozen C1 codegen facts remain valid; elapsed-time attribution is limited by the later [coordination disclosure](COORDINATION.md). This is not a review of the final API-only implementation.

This is a read-only investigation of the actual C1 benchmark ELF, requested
after preliminary C1 observations showed adverse no-due sweep results. C1 was
still running during this investigation. No source or executable was changed,
no benchmark was rerun, and this note does not replace the complete retained
campaign or infer a final performance result from partial observations.

## Source-to-executable binding

The executable's SHA-256 was independently recomputed and matched both
`results/full-paths-c1/manifest.json` and `build-receipt.json`:

`cb376a529f5938a46b2b8a8b684d6240b1200b992ae44d99700b96dad4831257`.

The manifest records source commit
`7eb44e102a1e58f635c2f2cd539dae6bbca9cd10`. Current source hashes also matched
the frozen source map at the time of inspection:

| Input | SHA-256 |
| --- | --- |
| Candidate `src/store.rs` | `904a3bc1e98c6d9103af3ba0db15ada829f303e509dc4c4e5b7dbef40a464b61` |
| Fixed F7 `f7_store.rs` | `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` |
| Benchmark `bench/src/main.rs` | `0a0e4f15aa4ccbca64ce0db587e071fff0873a3d9d45e3a2bc5678d565995df3` |

The executable is ELF64 x86-64. These are concrete `Store<u64, u64,
BuildHasherDefault<DefaultHasher>> as Native<u64>>::sweep_all` instances:

| Engine | Symbol address | Symbol length |
| --- | --- | ---: |
| Baseline | `0x25cc20` | 1,956 bytes |
| F7 | `0x25fc90` | 1,964 bytes |
| C1 candidate | `0x263300` | 2,016 bytes |

`addr2line -Cfi` also resolves actual timed call sites, not merely unused
symbols. For W10 (`no-due-sweep`), calls at `0x1b5029` and `0x1fd8d9`
target F7 and candidate respectively. For W11 (`no-ttl-sweep`), calls at
`0x1bd873` and `0x206123` do the same. Both resolve through the native action
at benchmark line 348 and `timed` at line 126. Additional throughput call sites
for W11 at `0x1bf571` / `0x207e21` resolve to the same instances.

## What F7 actually executes

F7 obtains its cursor using `lock xadd` at `0x25fcb2`, then calls the monotonic
clock at `0x25fcbd` and converts the result once before the shard loop. The
encoded cutoff remains in register `%r13`; the cursor start remains in `%r15`.

The essential unready-shard decision is:

```asm
25fd7c: lea    (%r15,%r12,1),%rax
          ... shard index and bounds ...
25fd9c: mov    0x28(%rbp,%rdi,1),%rax
25fda1: cmp    %r13,%rax
25fda4: ja     25fd70
```

The same unsigned `gate > tick` comparison handles both a finite future bound
and `NO_EXPIRY`. The skip returns directly to the increment/loop test.
Lock acquisition and table scanning lie after this skip.

## What C1 changes

The C1 zero-budget return is real: the branch at `0x263322` goes directly to
zero-result return, before cursor mutation and the clock. A full pass uses the
plain cursor load at `0x263365`; only a partial pass uses `lock xadd` at
`0x26332f`. Those intended deletions are confirmed.

Lazy observation introduces a second state machine inside the shard loop:

```asm
263390: mov    0x98(%rsp),%rax       # reload cursor start
263398: add    %r12,%rax
          ... shard index and bounds ...
2633b7: mov    0x28(%r13,%r14,1),%r15
2633bc: cmp    $-1,%r15              # NO_EXPIRY
2633c0: je     26349d
2633c6: cmpl   $-1,0x1c(%rsp)       # Option observation is None?
2633cb: je     2633e0               # acquire clock and convert first finite gate
2633cd: cmp    %rdx,%r15             # finite gate against reused tick
2633d0: jbe    26346d               # potentially due
2633d6: jmp    26349d
```

The empty `Option` is encoded with an invalid nanosecond value in a stack slot.
The first finite gate calls the clock at `0x2633e5`; later finite gates still
test that observation state before using the cached tick. This confirms that
the source's `get_or_insert_with` condition remains on the finite-gate loop
path rather than being hoisted away after its first execution.

For a finite future gate, C1 performs the extra sentinel test, stack-state test,
initialization branch and another branch/jump before continuing. It also reloads
the cursor from `0x98(%rsp)` each iteration, whereas F7 keeps that cursor in a
register. These are real additional instructions/loads in this linked binary.

For an **all-sentinel no-TTL** pass, the branch at `0x2633c0` skips the Option
test and clock completely. Therefore it is incorrect to attribute all of an
observed no-TTL regression to the per-finite-gate Option test: that test is not
executed in this workload. The extra cursor stack reload and changed loop and
branch layout remain. Static disassembly does not quantify their respective
cycle cost or establish that they alone explain the measured magnitude.

Both implementations use a 128-byte shard stride and the same gate offset
`0x28`. The C1 function's stack reservation is actually smaller (`0xd8` versus
F7's `0xe8`); do not describe this as a larger-stack regression. The narrower
fact is a different register allocation with one observed extra loop reload.

## No additional table scan on these paths

C1's write-lock acquisition starts at `0x26346d` / `0x263477`, after the gate
comparison; F7's starts at `0x25fda6` / `0x25fdb0`. A sentinel or finite future
gate bypasses both the lock and table scan in each implementation. The source
also leaves the due-shard scan and exact deadline check unchanged. No extra
record scan explains the no-due-path regression shown to this reviewer.

This is not a PMU finding: hardware cache events, branch misses and cycle
attribution are unavailable. The complete C1 results, including every adverse
run, must remain authoritative for the performance decision.

## Smallest justified C2 candidate

After C1 completes and is frozen, the narrow candidate to test is:

1. Keep the zero-budget early return.
2. Keep the full-pass cursor load and partial-pass fetch-add.
3. Restore one eager `now` and encoded `tick` outside the shard loop.
4. Restore the single F7 `gate > tick` skip; delete the sentinel and Option
   state-machine branches from the loop.

The sentinel comparison is redundant in that form because every finite encoded
tick is at most `NO_EXPIRY - 1`. The single comparison already skips infinity.
This spends one clock read per nonempty maintenance call to remove repeated
loop state handling. No ordinary point read/write receives a new clock or
summary access, and the metadata-only setter and lazy transaction/durable clocks
can remain independent changes.

A separate first-finite search followed by a second scan loop could preserve
lazy timing, but it duplicates traversal/control structure and needs additional
cursor and boundary handling. The observed regression does not justify that
extra implementation before testing the smaller eager-once restoration.

C2 must have a new source identity and retain C1 as a fixed adverse control.
At minimum compare no-TTL, finite-future, zero-budget, sparse and dense expiry
with the same shard counts and full operation definitions. Keep ordinary-path
and payload controls so a local sweep improvement cannot hide another complete
path regression. This note recommends a falsifiable deletion; it does not
claim that the unbuilt C2 already has F7's code generation or performance.

## Reproduction

Use the C1 receipt's exact ELF, not a later binary at the same mutable path.

```sh
nm -S -C path/to/c1-elf | rg 'Native<u64>>::sweep_all'
objdump -d --start-address=0x25fc90 --stop-address=0x25fe00 path/to/c1-elf
objdump -d --start-address=0x263300 --stop-address=0x2634c5 path/to/c1-elf
addr2line -Cfie path/to/c1-elf 0x1b5029 0x1fd8d9 0x1bd873 0x206123
```

Addresses and register details above belong only to the bound C1 ELF. The
compact extracts and hashes are retained instead of a multi-megabyte full
disassembly.
