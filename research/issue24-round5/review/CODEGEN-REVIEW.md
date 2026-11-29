# Actual release-binary code-generation receipt

Independent inspection by the hardware/prototype agent. The agent inspected
the existing executable only: **no rebuild, test or benchmark was run**.
Inspection uses the actual measurement executable, not a detached lowering
wrapper. Runtime correctness and timing belong to separate evidence.

## Identity and commands

- Source checkpoint supplied by root: R1a `afa5eb5` (full SHA in execution
  provenance).
- Executable: `prototype/target/release/nazo-state-issue24-actions`.
- SHA-256 before and after inspection:
  `dabc2b3e578821021893bc1a81efa1a23d7a20df25dc52eb8d88c415caa3d55e`.
- `file`: ELF 64-bit LSB PIE, x86-64, dynamically linked, debug information
  present, not stripped; BuildID
  `4a77d4f36ecaf13fdf8c1f83d655e121a8a5fd63`.
- `nm` and `objdump`: GNU Binutils for Debian 2.44.

Commands, with `BIN` replaced by the executable path above:

```sh
file BIN
sha256sum BIN
nm -n -C BIN
objdump -R BIN
objdump -d -C --no-show-raw-insn --start-address=0x17250 --stop-address=0x17a18 BIN
objdump -d -C --no-show-raw-insn --start-address=0x18dc0 --stop-address=0x1e110 BIN
objdump -d -C --no-show-raw-insn --start-address=0x16f20 --stop-address=0x17250 BIN
objdump -d -C --no-show-raw-insn --start-address=0x1f780 --stop-address=0x1f840 BIN
objdump -d -C --no-show-raw-insn --start-address=0x1fc30 --stop-address=0x1ff20 BIN
objdump -d -C --no-show-raw-insn --start-address=0x20090 --stop-address=0x20230 BIN
sha256sum BIN
```

All addresses below are linked ELF virtual offsets, before the runtime PIE
base. The executable and symbol table, not the source layout, determine them.

## Proving connection to the actual timed loops

`main` starts at `0x18dc0`. The generic measurement routines have been
inlined there, but their operation bodies remain real callable symbols.
Dynamic relocations identify GOT entry `0x5f320` with `Instant::now` at
`0x321c0`, and `0x5f328` with `Instant::elapsed` at `0x321d0`.

| Measured throughput path | Start timer | Repeated operation call | Loop back edge | Stop timer |
| --- | --- | --- | --- | --- |
| Grid eager tags | `0x1b0a0` | `0x1b1b2 -> 0x176e0` | `0x1b1fa -> 0x1b110` | `0x1c793` |
| Grid factored tags | `0x1d050` | `0x1d162 -> 0x17250` | `0x1d1aa -> 0x1d0c0` | `0x1d718` |
| Coimage global lazy | `0x1b4cd` | `0x1b562 -> 0x16f20` | `0x1b594 -> 0x1b520` | `0x1cae4` |

Each loop reads the actual request vector, passes the mutable state address,
calls the listed operation body and combines returned values into the
checksum before its back edge. The post-timer checksum comparisons remain
in the binary (`0x1c799`, `0x1d71e`, `0x1caea`, respectively). The latency
branch separately calls the same factored operation at `0x1d66a`, followed
by a per-operation elapsed call at `0x1d6a7`. These connections distinguish
this check from inspection of an unused helper.

## Retained physical maintenance

### Factored grid

`Operation::apply::<FactoredTags>` is at `0x17250`.
The elementary feedback path loads the selected residual column at
`0x172ef`, combines it with the stored image, mask and bias, and performs a
memory XOR to the selected row tag at `0x17302`:

```text
172ef  mov  (%rcx,%r15,8),%rcx
17302  xor  %rcx,(%rdx,%r12,8)
17306  testb $0x1,0x58(%rbx)
1730f  mov  %rcx,0x60(%rbx)
```

The last store is reached only on the odd-replica branch and writes the
updated image. There is no column-array traversal on this elementary action
path. The snapshot path loads both old source-column terms before the tag
stores, then combines image changes; the compiler has not turned it into
two sequential source observations.

The returned column query still loads residual summary memory and image
memory (`0x172b9`–`0x172bd`). Raw querying calls `FactoredTags::get` at
`0x1fc30`, whose normal path loads a raw residual at `0x1fc6a` and reads its
tag at `0x1fc8f`. Point mutation calls `xor_at` at `0x1fe00`; raw and
residual-summary memory XORs remain at `0x1fe15` and `0x1fe84`.

### Eager grid and direct control

`Operation::apply::<EagerTags>` is at `0x176e0`. Its elementary feedback
path modifies the tag at `0x17793`, then, for a nonzero delta and odd
replicas, traverses the actual column-summary array. The loop
`0x177e0`–`0x17809` loads two 16-byte vectors with `movdqu`, XORs the
broadcast delta using `pxor`, and stores both vectors back. Scalar tail
memory XORs remain at `0x17820` with a back edge at `0x1782a`.
The repeated summary maintenance is present and SIMD-vectorized; it was
neither optimized away nor deliberately inhibited to favor the factored
variant. Equivalent snapshot maintenance loops are also present.

The direct control's measured `Operation::apply::<Direct>` at `0x17580`
calls `Direct::xor_row` through GOT entry `0x5f268`, which resolves to
`0x20090`. Its raw row update has vector loads/XORs/stores at
`0x20120`–`0x20145`; its separate odd-replica column-summary loop appears
at `0x201b0`–`0x201d9`. Raw/column observations load memory at `0x17670`
and `0x17674`. Thus the direct control retains both charged data mutation
and maintained-column semantics.

### Full coimage family

`Operation::apply::<GlobalLazy>` at `0x16f20` performs an actual selected
residual load (`0x16f7a`), reads the maintained residual sum and current
tag, and stores the new tag (`0x16f94`) on its feedback branch. Point XOR
updates the raw residual and residual sum at `0x16fb8` and `0x16fbc`.
The result read at `0x16fa5` is a real residual access combined with the
current tag. This is the ordinary global-lazy implementation; no codegen
claim distinguishes it from that known mechanism.

`EagerCoimage::xor_at` at `0x1f780` retains the derivative traversal and
conditional exclusion of the changed coordinate, with memory XORs at
`0x1f7f0` and `0x1f7fc`. The coimage direct feedback at `0x17190`–`0x171b9`
retains vectorized full-array loads/XORs/stores. These are source-described
maintenance alternatives compiled into actual machine work.

## Adverse costs and limits

The compiler also retains dynamic division, overflow/bounds checks and
request-structure copies. For example, the factored raw getter performs
division at `0x1fc7f` or `0x1fc9c` and the point mutator has two index
divisions. Those costs remain part of any measured tiny/pure-point penalty;
this receipt does not assume that algebraically constant work is free.

This inspection establishes that the selected actual timed paths retain
state reads/writes and the expected difference between traversed and
factored maintenance. It is not an instruction-count benchmark, a proof
about every runtime branch, or a PMU measurement. In particular, ordinary
memory `xor` is not an atomic operation; `xchg %ax,%ax` in aligned code is
a no-op, not evidence of memory RMW/coherence traffic. SIMD instructions
show vectorized code, not a measured cache/bandwidth benefit. Cycles,
misses, coherence, physical isolation and general engine performance remain
outside this receipt.
