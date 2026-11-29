# Frozen harness ELF review

## Finding and scope

The admitted x86-64 release executable retains real native `Vec<u8>` and
`String` allocation, nonzero byte filling, borrowed byte sampling, publication,
and synchronous destruction paths. Baseline point reads still perform central
reader-count atomic read/modify/write instructions. Inline reader admission
still performs an atomic exchange on its participant slot. The stack transaction
control removes the guard-vector allocation in the actual pair routes, consistent
with the independent allocation census.

This is a static code-generation check of the frozen executable, not a benchmark
or a hardware execution trace. No rebuilding or benchmark execution was needed.
It does not prove the number of instructions executed by every operation, cache
traffic, fairness, latency, memory safety, or complete lifetime correctness.
Those require the separate semantic tests, census, and admitted measurements.

## Binding and method

- Executable: `harness/target/release/bench-coordination` relative to this
  research directory; ELF64, little endian, x86-64 PIE.
- SHA-256:
  `8b0152f01a27795ffac54ecb020f949044ddfef04835faf5809b6f5e1c120676`.
- Matches `harness/ADMISSION.json`; all 21 source hashes in that receipt also
  matched the reviewed files.
- The manifest requests ThinLTO, one codegen unit, and release debug level 1.
- Inspected `nm -C`, `objdump -dC --no-show-raw-insn`, `objdump -s -j .rodata`,
  and ELF relocations. Full assembly is a temporary scratch file and is not a
  committed artifact.
- Addresses below are link-time virtual addresses in this exact PIE, before
  the runtime load bias. They are not stable across builds.

`Client` discriminants are Baseline=0, Stack=1, Fair=2, Mutex=3, Inline=4,
Parked=5. Decoding the signed relative dispatch tables, then following branch
targets, distinguishes the actual routes despite inlining and merged helper
symbols. Relevant entries are:

| Route | Dispatch table | Baseline entry | Stack entry | Inline entry |
| --- | --- | --- | --- | --- |
| Point read in `Args::perform` | `0x9534` | `0x3e205` | `0x3e733` | `0x3e4b9` |
| Pair read | `0x94d4` | `0x3789c` | `0x37f0a` | `0x37a08` |
| Pair update | `0x94bc` | `0x30439` | `0x30ac6` | `0x305aa` |

Dynamic relocation targets include `malloc` at GOT `0x8c720`, `free` at
`0x8c730`, and `memset` at `0x8c750`. This identifies real allocator/library
calls rather than merely suggestive source or symbol names.

## Native point path

Baseline point update enters at `0x3e346`. Its hit/update path retains:

| Step | Instruction evidence |
| --- | --- |
| New version and nonzero pattern | `0x3faa9` loads the old version, `0x3faad` increments it, `0x3fab3` ORs the low byte with 1. |
| Dynamic Vec buffer allocation | `0x3fad6` passes the runtime payload length; `0x3fad9` calls `malloc`. |
| Fill the buffer | `0x402ce`–`0x402d4` pass that pattern, allocated pointer, and length; `0x402d7` calls `memset`. |
| Separate native String allocation | `0x402dd` passes 20 bytes; `0x402e2` calls `malloc`. |
| String content | `0x402f1`–`0x402f9` copy the first 16 bytes from label data; `0x402fd` stores its last four bytes. |
| Native table publication | `0x4036f`–`0x4037b` preserve the previous payload; `0x403a8`–`0x403c2` store the replacement payload fields and version into the table. |
| Release followed by old-buffer destruction | `0x403ce` performs writer unlock; the old Vec buffer is freed at `0x40743`, and the nonempty old String takes `0x40755` to the `free` call at `0x411e7`. |

Baseline point read follows a native hash-table lookup and then samples the
borrowed payload. At `0x3f696` it reads Vec length; `0x3f6ab` loads the stored
buffer pointer, and `0x3f6af` executes an indexed `movzbl` from that buffer.
`0x3f6ba`–`0x3f6c7` check the sampled byte against the stored version OR 1.
The String pointer is loaded at `0x3f6fb`, its indexed byte is read at
`0x3f706`, and `0x3f70a` compares it with the expected label byte.

The observed point path therefore is not a descriptor-only operation or a
constant checksum substituted for native byte access. Sampling reads selected
bytes, not the entire Vec on each read; full terminal validation remains a
separate harness check.

## Native pair path

Both pair replacements retain two independently allocated and filled native
payloads. The table lists allocator/fill call sites on the corresponding
dispatch route, followed through the normal successful nonempty-payload path:

| Backend | First Vec malloc / memset | First String malloc | Second Vec malloc / memset | Second String malloc |
| --- | --- | --- | --- | --- |
| Baseline | `0x320c9` / `0x3229c` | `0x322a7` | `0x32325` / `0x32417` | `0x32422` |
| Stack | `0x31f6d` / `0x34daa` | `0x34db5` | `0x34e2d` / `0x34e5c` | `0x34e67` |
| Inline | `0x31f14` / `0x335c0` | `0x335cb` | `0x33649` / `0x3373b` | `0x33746` |

The nonzero pattern comes from incremented shared pair version OR 1: for
example Baseline `0x32090`–`0x320a3`, Stack `0x31e9a`–`0x31ead`, and Inline
`0x31e30`–`0x31e43`. Both String calls request 20 bytes and write the label.

The common pair-read callback starts at `0x444c0`; `0x444e7`–`0x444eb` compare
the two stored versions. Actual left/right Vec byte reads occur at `0x4451d`
and `0x445ad`. Left String byte is read at `0x44576` and checked against label
data; the right String byte participates in the memory comparison at `0x445df`.
The callback returns two Keep changes only after these native reads/checks.

Native retired-buffer destruction also survives code generation. Baseline
releases the guard Vec at `0x34061`, then its retired-payload loop calls the
`free` pointer at `0x340a6` / `0x340b5` for Vec/String; the retired-record loop
has corresponding calls at `0x34108` / `0x34115`. Stack releases its two
possible guards at `0x35789` / `0x357a2`, then has corresponding payload frees
at `0x357e4` / `0x357f1` and record frees at `0x35848` / `0x35855`.
Length/capacity tests choose which retirement container is populated. This
is evidence of retained synchronous cleanup, not an independent proof that
every possible lifetime path drops exactly once.

## Coordination and the deleted allocation

### Baseline central reader count remains

On the Baseline point-read path, `0x3f43c` computes state + 16 and `0x3f440`
executes `lock cmpxchg %rcx,(%r15)`. Release loads -16 and executes
`lock xadd %rax,(%r15)` at `0x3f7c7`. These are actual memory RMW instructions
on the shard lock state, not compiler-eliminated bookkeeping. This establishes
the mechanism; it does not measure resulting cache-line transfers.

### Inline participant announcement remains

The Inline point-read path loads the writer gate at `0x3e550`. It sets the
participant announcement with `xchg %al,0x0(%r13,%r15,1)` at `0x3e582`, after
loading 1 into `%al`. It then rereads the gate at `0x3e58a`. The index uses
the cache-padded participant-slot stride. Rejection clears the slot with
`movb $0,...` at `0x3e597` before retrying.

That memory `xchg` is the x86-64 lowering of the SC announcement store. It
must not be confused with register-only `xchg %ax,%ax` alignment instructions
elsewhere in the disassembly. Distributed announcements move shared work;
they do not make the reader path free of synchronization.

### Stack removes the pair guard buffer, with native work retained

Baseline pair read allocates a 32-byte guard buffer at `0x37943` / `0x37948`
(`mov $0x20,%edi`; `call malloc`). Pair update does the same at `0x304d6` /
`0x304db`, before constructing any native replacement. The guard Vec drop
helper at `0x1fd90` unlocks its entries and finally calls `free` at `0x1fdfd`.

Stack pair read instead zeros 16 bytes at `0x38006`–`0x3800a`, stores guard
pointers in `0x40(%rsp,%r13,8)` at `0x38020`, and acquires the same underlying
RwLock at `0x38054`. Stack pair update similarly initializes stack slots at
`0x30bbd`–`0x30bc1`, writes guard pointers at `0x30be0`, and locks at
`0x30c13`. Neither admission route allocates a guard buffer. The specialized
two-Option guard-array drop helper at `0x1f5e0` performs only guard releases
and slow-unlock calls; there is no guard-buffer `free`.

This matches the census's **one fewer allocation and one fewer deallocation,
32 fewer requested bytes per successful N=2 transaction**. It does not make
pair updates allocation-free. Native payload allocation remains, and both
routes still allocate 112-byte and 176-byte retirement containers (Baseline
`0x324ef` / `0x3251d`; Stack `0x34f34` / `0x34f65`). The census constructed
incoming native values outside its measured Store window; this harness
constructs replacements inside the transaction callback. Their total allocation
counts must therefore not be equated without accounting for those windows.

## Reproduction and remaining boundaries

From the repository root, inspect the same binary, for example:

```sh
sha256sum research/minimum-coordination/harness/target/release/bench-coordination
nm -C research/minimum-coordination/harness/target/release/bench-coordination
objdump -dC --no-show-raw-insn --start-address=0x3f430 --stop-address=0x3f455 research/minimum-coordination/harness/target/release/bench-coordination
objdump -dC --no-show-raw-insn --start-address=0x3e570 --stop-address=0x3e5a5 research/minimum-coordination/harness/target/release/bench-coordination
```

This review samples the requested point/pair native mechanisms and explicitly
traces the key Baseline/Stack/Inline routes. It is not an exhaustive audit of
every backend, unwind path, allocator internals, or terminal Store destruction.
Presence and reachability of instructions do not establish their cost, and
this one x86-64 ELF does not promise the same lowering on another compiler,
target architecture, profile, or source revision. Allocation census and
exactDrop checks remain the empirical lifetime evidence; measured throughput,
process CPU, and latency must come from the admitted runs.
