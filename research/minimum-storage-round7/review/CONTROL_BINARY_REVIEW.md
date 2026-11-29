# Control source and measured ELF review

Reviewer: the controls-library author, reviewing the separately authored harness
and its actual release binaries. This is an internal cross-review, not external
independent certification. No benchmark was executed during this review, and no
implementation source was changed.

## Bound executables

| Executable | SHA-256 |
|---|---|
| `/tmp/nazo-q7-target/release/mapbench` | `254199c83f39cef20d132d408c0cf058a4e691421b0ba89560c1bfe6c9001257` |
| `/tmp/nazo-q7-target/release/enginebench` | `cec938adf4c78620f03fe6b671bfc2762f4a99b3f31474089971f6ea4f43106f` |

The `.comment` section identifies rustc 1.100.0 (`0ef1bc386`, 2026-11-09) and
LLD 23.1.5. Parent build settings are native target, thin LTO and one codegen
unit. The detailed machine-code checks below concern `mapbench`; `enginebench`
is hash-bound here, while its six-predicate source delta and semantics have
separate review. Later binaries require a new receipt.

## 1. Same-layout hash reuse is a real machine-code ablation

The main pair is `Cached<K,V,S,false,true>` (`recompute`) versus
`Cached<K,V,S,true,true>` (`filtered`). Both keep the same 64-byte record for
`K=Bytes<256,true>`, `V=Owned`, `S=Fold`, with the stored hash observed by their
full-hash equality prefilter. `REUSE` changes only the resident rehash callback.

The actual Fold insert routines contain the same hash-field store:

```asm
26d73d: mov %rbx,-0x40(%rax)   # recompute insert
26e300: mov %rbx,-0x40(%rax)   # filtered insert
```

DWARF inline names identify both as writes of `CachedRecord<Bytes<...>,Owned>`.
Adjacent instructions write Key and Value headers into the same record. Thus
the recomputing control's hash store was not optimized away.

Both timed read arms call the **same merged** `read_sum` routine at `0x243660`.
For example, the `Bytes<256,true>` mode calls it at `0xa75b8` from
`Cached<true,true>` and at `0xa783f` from `Cached<false,true>`; DWARF inline caller
names identify the two types. This rules out a source-level `REUSE` branch on
their common lookup path. Both use this candidate sequence:

```asm
24370c: cmp  %r12,-0x40(%r14)  # full resident hash
243710: jne  243748
243712: cmp  %r13,-0x28(%r14)  # full Key byte length
243716: jne  243748
243727: call *...             # bcmp, only after both comparisons
```

The rehash distinction is also present. Recompute insert calls `0x256cb0`
at `0x26d7aa`; reuse insert calls `0x256210` at `0x26e36f`. The reused-hash
rehash function reads the stored hash directly at `0x2562ff` and in its
same-capacity rehash path at `0x256540`. The recomputing function instead reads
the resident Key pointer/length at `0x256e04`/`0x256e08`, then executes the Fold
hash path, including the long-byte hash call. LLVM merges reused-hash functions
across hasher/Key variants when their code is identical; their surviving symbol
names alone must not be mistaken for the caller's full type.

This establishes the intended mechanism. It does not prove that it pays for
the record footprint over a complete workload; the `lean` and `direct` controls
remain necessary.

## 2. Hash-only work has not disappeared

The `hash_only` loop retains the caller Key load, byte pointer/length reads,
Fold computation and checksum accumulation. In the `Bytes<256,true>` mode:

```asm
a7feb: mov 0x8(%rax),%rdi     # Key bytes
a7fef: mov 0x10(%rax),%rbp    # Key length
a80aa: call *%r9             # long Fold byte hash
a807f: mulx %r13,%rax,%rcx   # final hash mixing
a8084: xor %rax,%rcx
a8087: add %rcx,%r14         # returned checksum
a808d: jne a7fa0            # next query
```

`readelf -rW` resolves the loaded slot `0x2b3268` to `0x57380`, the actual
`foldhash::hash_bytes_long` symbol. DWARF maps the loop to `mapbench.rs`'s
`hash_only` interval. The iterator cycles over the trace; input construction
and the independent expected-result calculation remain outside this interval.

## 3. SIMD control groups remain 16 bytes

The pinned hashbrown `control/group/mod.rs` selects `sse2::Group` on x86_64;
that type wraps `__m128i`. Actual lookup instructions agree:

```asm
2436c3: vmovdqu  (%r14,%r15,1),%xmm2
2436c9: vpcmpeqb %xmm1,%xmm2,%k0
2436cf: kortestw %k0,%k0
```

These are 128-bit loads/comparisons even though native code uses EVEX mask
registers. Later probe offsets advance by `0x10`. There is no 64-byte Swiss
control group. Wider YMM moves elsewhere copy records; they do not establish
a wider lookup group. Assembly establishes static operations only, not retired
instruction counts, cache misses, transferred cache lines or PMU measurements.

## 4. Ordinary native storage has no added owner indirection

The control source stores `K` and `V` inside `HashTable` records, and the
selected live lookup computes the record address using a 64-byte stride. Its
hash, Key header, native Value header and id are directly in that allocation.
There is no outer per-entry `Box`, `Rc` or `Arc`, and no lock/refcount RMW in the
inspected dictionary read/insert routines. This observation is scoped to these
dictionary paths, not to every symbol linked into the process.

`Owned` deliberately contains a Vec. After lookup, the measured `Payload::word`
loads that Vec's data pointer and reads its bytes (`0x2437ca`, `0x2437ce`). This
is required payload work in the chosen contract, not accidental table node
indirection. `boxed256` is an explicit separate payload control; it must not be
merged into the ordinary inline-native conclusion. Baseline engine locks are
also necessary semantics, not removed by this review.

## 5. Source/harness boundaries

- `recompute`/`filtered` share trace, layout, filter and table API; `cached` versus
  `filtered` isolates the additional full-hash predicate. Every match still uses
  complete Key equality. The controls' exact-collision and owned-lifetime tests
  are bound in `controls/VERIFICATION.json`.
- `HashTable::entry` reserves before searching. `LazyCached` intentionally pays
  a separate absence lookup to defer structural change. The full-capacity test
  demonstrates that difference; it is not automatically a global improvement.
- The current harness records the reserve request and pre-reserve geometry and
  requests `capacity()+1` additional capacity, ensuring a real capacity event.
  Churn can evolve capacity differently, so record counts/bytes must accompany
  any comparison; do not attribute a different resize schedule to hash reuse.
- The hot read/hash trace uses `iter().cycle()`. Batch time still includes trace
  indexing, bounds/assert checks, checksum work and the selected payload read.
- Ordinary byte queries are newly represented Keys and perform current hash and
  exact lookup. Reusing a resident hash does not eliminate hashing a new query.
- The deterministic Sip control does not vary a keyed `RandomState` seed.
  Fold's fixed seeds are an experiment fixture, not a proposal to weaken the
  engine's caller-selected hashing contract.
- Allocation bytes exclude Key/Value heaps and allocator overhead. RSS/PSS
  include query fixtures and retained allocator pages. Neither static assembly
  nor wall time justifies an inferred cache-miss or ownership-allocation count.

## Reproduction commands

Run against the exact SHA-256 binaries above. Outputs were inspected in memory;
no large disassembly dump is committed.

```sh
sha256sum /tmp/nazo-q7-target/release/mapbench /tmp/nazo-q7-target/release/enginebench
readelf -p .comment /tmp/nazo-q7-target/release/mapbench
nm -S -C /tmp/nazo-q7-target/release/mapbench
readelf -rW /tmp/nazo-q7-target/release/mapbench
objdump -d -C -l --no-show-raw-insn --start-address=0xa4bc0 --stop-address=0xbecff /tmp/nazo-q7-target/release/mapbench
objdump -d -C -l --no-show-raw-insn --start-address=0x243660 --stop-address=0x2439f5 /tmp/nazo-q7-target/release/mapbench
objdump -d -C -l --no-show-raw-insn --start-address=0x26d4b0 --stop-address=0x26d806 /tmp/nazo-q7-target/release/mapbench
objdump -d -C -l --no-show-raw-insn --start-address=0x26e070 --stop-address=0x26e3d2 /tmp/nazo-q7-target/release/mapbench
objdump -d -C -l --no-show-raw-insn --start-address=0x256210 --stop-address=0x256756 /tmp/nazo-q7-target/release/mapbench
objdump -d -C -l --no-show-raw-insn --start-address=0x256cb0 --stop-address=0x2574ac /tmp/nazo-q7-target/release/mapbench
```

Result: no source or binary blocker found for the declared controlled
measurements. This is not a performance result or authorization to merge an
engine change.
