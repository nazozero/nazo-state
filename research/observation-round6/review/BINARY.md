# Independent C1 binary review

**Evidence class: STATIC.** This review reads the ELF used by C1. It does not
compile another binary, run the map, collect a timing sample, or measure PMU
events. The compatibility reviewer is separate from the implementation and
timing author. The inspected route and allocator claims pass with the scope
below. A broader claim that rebuild contains no full-Tile stack staging would
be false: new-directory initialization still has that implementation cost.

## Artifact binding and method

The C1 manifest identifies source commit
`fb36243217146078742078e290151b63f491d231`, Rust **1.100.0**
`0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM **23.1.5**, Edition **2024**,
and `-C target-cpu=native`. This reviewer independently hashed the actual file
at `prototype/target/round6-native/release/bench`:

```
fb03adf898ef150eb24eaf95da351d6ba9ce0728183f7f1e92e30d58aadbc879
```

It matches `results/c1-minimum-cost/manifest.json`. The measured source hashes
are `lib.rs` =
`51ccd35b8fd377709d71d493585ae91c03d197ba62bf3b7ee48aa2ac4aba4ec2`
and `src/bin/bench.rs` =
`aead8db249f02e7568f014fb03444a18fc0273fdf32993909abfdbb0b221931d`.

GNU `nm -n -C` and GNU objdump **2.44**, Intel syntax, were used to identify
and read bounded function bodies. Only selected short excerpts are retained
in [BINARY_SELECTED.asm](BINARY_SELECTED.asm); their ranges and digest are in
[binary_receipt.json](binary_receipt.json). Addresses are ELF virtual addresses
before any process relocation. Raw process traces and complete disassemblies
are not added to the repository.

The demangled rebuild symbols name `Collision`, because the compiler shares
layout-compatible bodies. Actual u64 insert call sites establish the relevant
binding; this is not an inference from a similar source instantiation:

| u64 mode | Call instruction | Actual rebuild body |
|---|---:|---:|
| 0, address color | `0xe6712` | `0xdedf0`, symbol mode 0 |
| 1, explicit color | `0xe6b92` | `0xdf6d0`, symbol mode 1 |
| 2, colored eager hash | `0xe7082` | `0xe0070`, symbol mode 2 |
| 3, uniform eager hash | `0xe7324` | `0xe0070`, same mode 2 body |

## Main-owner route dependencies

### Mode 0: the native hash load is skipped on the eligible branch

At `0xdf526`, `rbx` receives one native pointer directly from the old Tile's
owner array. `0xdf52a` clears that owner in place. The emitted branch tests
distinguish shrink, eligible projected growth and fallback growth. Projected
growth is still limited to the fixed origin's four available hash bits; source
conditions and the compiled prelude enforce that limit.

On the projected branch, `0xdf549` performs `shrx rdi,rbx,rdx`, followed by
the four-bit mask, the origin adjustment, the new-bit mask, a shift and the old
source prefix. All of these are register/address arithmetic. The instruction
`0xdf56f: mov rdi,QWORD PTR [rbx]` is the cached native hash read, and the
eligible branch jumps over it. Thus the **architectural main-owner route
dependency on a native hash load really is absent** in this ELF. Native K/V
are not read to derive that projected route.

This claim is narrower than a promise of no native memory traffic during a
whole rebuild. Overflow placement has a native `next` store. Old spill traversal
at `0xdf5f8` reads the hash and `0xdf5fb` reads native `next`; those reads remain
charged. Growth beyond the available address-bit window executes the fallback
hash load. Speculative execution and cache residency were not measured.

### Mode 1: the same hash-load elimination is available explicitly

At `0xdfe78`, `r9` receives the old main owner. `0xdfe8b` extracts its four-bit
route from `[r8+0x20]`, the explicit routes word in the old Tile header.
`0xdfea9` through `0xdfebd` derive the projected destination and jump over
`0xdfec4: mov rdi,QWORD PTR [r9]`. The explicit control therefore also removes
the native-hash dependency on eligible growth.

The explicit word is in the same 64-byte header that contains the tags. Its
access is not another pointer-following locator. This control still maintains
the destination nibble: `0xdfe42` through `0xdfe62` mask, merge and store the
routes word. Address color avoids that particular word maintenance while
paying its allocation policy. The static audit does not determine which total
cost is smaller.

### Eager growth and shrink

In the shared eager body, `0xe06c5` and the second unrolled owner at `0xe0718`
read the native hash on growth before applying the new directory mask. Modes
2 and 3 therefore provide a genuine native-hash route control for this layout.

Every mode uses the old source prefix on main-owner shrink. The hash load is
skipped there, including in the eager body. Mode 1 still transfers its explicit
nibbles. Old spill traversal reads hash and next in all modes. Calling every
shrink owner a native-hash route would misdescribe the emitted code.

## Uniform allocation and integer division

Mode 3's hot allocation path is a genuine single free list. `0xe7329` reads
`[map+0x40]`; if nonempty, `0xe7332` takes that slot's next-free pointer, and
`0xe771b` writes the same head. The new Node is then initialized. Removal
at `0xe79a8` through `0xe79af` returns the vacant slot to that same head.
There is no 16-head color-selection scan or class calculation on these paths.

When empty, a new slab still initializes **512 vacant slots**. The normal
stride path has an unrolled link-writing loop beginning at `0xe7690`, bounded
by the slot count. This is required by the current eager free-list
representation; it is not a color-selection scan, nor a theorem that every
allocator must eagerly initialize every slot. The emitted function also has
a stride-specialized initialization branch. No claim of a loop-free allocator
is made.

Colored allocation chooses the requested head directly, and new-slab class
calculation uses `shrx` and `and 0xf` at `0xd5f84`. Colored removal does the same
at `0xe698f`. The earlier runtime `/ stride` has not reappeared as a hardware
integer divide.

A mnemonic scan of the eleven complete bounded bodies listed in the receipt
finds **zero `div` or `idiv` instructions**. This is scoped to those bodies,
including their inlined allocation paths; it does not cover every external
allocator/library callee or every symbol in the executable. Constant division
in the capacity calculation is lowered to multiply/shift operations, which
still have an execution cost.

## Tile movement: resolved drain copy, remaining initialization copy

The old directory drain now reads and clears one owner at a time directly in
the old Tile. The tag is read from that same old Tile only when placing its
owner. The observed main loops contain no old-Tile-to-stack 192-byte staging
copy. This confirms the specific repair to the earlier drain implementation.

**New-directory construction still materializes an empty Tile on the stack
and copies its full 192-byte extent to the new allocation.** Mode 0's first
instance is `0xdef10` through `0xdef87`: four vector stores initialize the
128-byte owner array; overlapping stores initialize the 48 bytes of header
members; six 32-byte transfers then write destination offsets 0, 32, 64, 96,
128 and 160. The header's padding is not a promised zeroed data field. Mode 1
has the corresponding code at `0xdf810`, and eager mode at `0xe0160`.

The loop is unrolled, so the template is materialized again for subsequent
new Tiles. This is a compiler lowering of the current `Tile::new()`/collect
constructor, separate from draining old ownership. No libc `memcpy` call is
needed for these full-extent vector transfers. An absence-of-`memcpy` symbol
scan would therefore miss the remaining cost. The initialized directory bytes
and this temporary staging must be distinguished when discussing unavoidable
representation work versus current generated-code overhead.

The initialization pattern occurs in all three inspected rebuild bodies. It
does not invalidate the route-dependency finding, and it supplies no measured
estimate of how much elapsed time that finding saves. The frozen C1 source and
binary are left unchanged.

## Interpretation

This ELF supports the conditional address-route construction and its explicit
control: both can omit the dependent native hash load on projected main-owner
growth. It also supports a proper uniform free-list control. It supplies no
evidence that colored allocation, stable addresses, or either route scheme is
the shortest complete implementation or wins against ordinary inline Swiss.
Those questions belong to the equal-semantics end-to-end experiment.

All findings here are architectural instructions and source-to-ELF bindings.
They are not cache-line fill counts, cache-miss reductions, DRAM savings,
cycle bounds, PMU observations, or concurrent lifetime results.
