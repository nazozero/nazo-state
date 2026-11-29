# Actual C3 binary review

This is an internal second-agent inspection of the executable used by the
accepted C3 complete-map campaign. It does not substitute a specimen build,
rerun a benchmark, establish retired hardware counts, or grant merge approval.

- Frozen source: `e3044069ffa13af9d0ee42740cb25db460f3d146`.
- Actual executable SHA-256, independently recomputed:
  `6ee2b541d75036546973dd0843673d88a7829efbb321baecab760634dbedb970`.
- The campaign manifest records the same identity, Rust 1.100.0, Edition
  2024, release optimization and `-C target-cpu=native`.
- `R3_BINARY_REVIEW.json` records complete-symbol disassembly commands and
  hashes, symbol sizes, selected instruction intervals and ELF relocations.
- `R3_SELECTED.asm` retains ten compact excerpts from that exact binary.

## The R2 aggregate staging pattern is removed

Every complete `u64` `COUNT=false` projection-map `reserve` symbol was
examined, including the modes not selected for C3 timing:

| Mode | Start address | Symbol bytes |
| --- | --- | ---: |
| joint | `0x120ac0` | 1,348 |
| node_role | `0x1215d0` | 1,348 |
| free_eager | `0x1220f0` | 1,308 |
| free_window | `0x122b90` | 1,544 |
| pointer_window | `0x1237e0` | 1,761 |
| explicit_window | `0x124770` | 2,306 |
| pointer_compiled | `0x125930` | 1,761 |

None contains a reference to `memcpy`, its resolved GOT entry `0x17a2a0`,
or the former immediate size `0x138` = 312. More directly, the inspected old
tile loops load each owner word from the old directory and clear that same
word in place. For eager projection, `0x122301` loads an owner and
`0x122305` clears its old slot; the next non-null path reads the native
cached hash at `0x122312`. For the compiled pointer mode, the analogous
owner take and clear are at `0x125bde` and `0x125be2`.

This confirms removal of the **specific whole-tile aggregate staging**
observed in the R2 executable. It does not mean the whole application has no
copies: small plans, four pointer words passed to a decoder, directory
initialization and other ordinary data movement remain. A native value is
not copied by the owner transfer. Nor does the static comparison quantify
how many bytes the processor moved or how many cycles the source correction
saved. All projection modes received the common source correction, and
R2/C3 ran different timed workload lengths and construction contracts.

## Projected routing still removes a native-field dependency

The free-window path takes an old owner at `0x122e0f`, then branches on
whether the retained projection suffices. The projection branch at
`0x122e27` reads the header lane, extracts route bits, and joins the common
destination path without the native hash load at `0x122e60`. That latter
load remains on the refinement branch.

Compiled pointer mode calls `future_homes::<6,false>` at `0x125b90` before
draining a tile. On the projected first-split branch, it then combines the
decoded bit and opaque tag at `0x125bef`–`0x125c26` and places the owner at
`0x125c41`. There is no owner-to-native-hash dereference on this branch.
The spill route still loads a native hash at `0x125d04`; exceptional and
refinement work has not disappeared.

The explicit-bit control reads its spare header word at `0x1249fa`,
extracts the owner bit at `0x124ab5`, and combines it with the tag. Its native
hash load at `0x124b00` lies on the fallback branch. This confirms that the
strong packed-bit control also avoids the intended native-field dependency.
The advantage is not unique to permutation encoding.

## The compiled controller is an indexed decoder

The compiled `future_homes` helper loads four owner words into a small
array and calls `pointer_orbit_compiled::decoded` at `0x109ef2`. The
decoder starts at `0x1270a0`: it reads the four pointer words, tests vacancy
and compares pointer values to compute ranks. The last normal block forms
an index and reads one `u16` entry at `0x1272b5`. ELF relocation
`0x17a448` resolves its table base to `DECODER` at `0xb17e`.

The 79-row reference-family scan is absent from this decoder. Pointer
comparison, index formation, the table read, vacancy handling, state repair
and owner movement still have physical cost. The emitted static tables are:

| Table | Actual read-only symbol bytes |
| --- | ---: |
| INSERTIONS | 920 |
| DECODER | 1,250 |
| REMOVALS | 368 |
| **Total** | **2,538** |

These are shared executable table payload bytes, not per-tile allocation or
an instruction-cache measurement. The helper's demangled type includes
`Bytes<256>` after LTO sharing, but its call from the inspected `u64`
reserve function is explicit; it is not a different benchmark specimen.

## Actual query SIMD and exact lookup remain present

The representative free-family `u64` read kernel starts at `0x50db0`.
In its timed negative-query loop, the emitted comparisons at `0x51d26`
and `0x51d31` read **128 and 256 bits**, respectively. Combined masks cover
the 48 tag bytes. Describing the source's three 128-bit intrinsic operations
as three emitted loads would be wrong for this binary.

After a candidate bit is selected, the code loads the owner word and checks
the native cached hash and complete `u64` key. If the main match mask is
empty, it still examines the tile's overflow head; a main-header negative
does not independently prove that the whole dictionary lacks the key.
This ordinary query path does not call the pointer decoder.

The actual lean Swiss read kernel starts at `0x4d430`. Its negative loop
loads sixteen control bytes at `0x4e073`, performs vector byte comparison
at `0x4e079`, selects candidate owners and compares cached hash/key at
`0x4e0a2`/`0x4e0a8`. It retains an optimized vectorized control path and
exact native-node semantics. It is not a scalar or value-copying straw man.

## Evidence boundary

All excerpts were selected by instruction start address **after disassembling
the entire containing symbol**. This avoids accidental decoding from a
mid-instruction byte. The receipt preserves enough commands and identities
to reproduce the static inspection against the saved actual executable.

Static instructions establish retained dependencies and the absence of the
specific reserve staging sequence. Dynamic cache misses, coherence traffic,
retired instructions, decoder frequency and cycle contribution require
separate admitted measurements. Neither source counters nor this assembly
review provide them. The C3 numerical interpretation is in
`C3_MEASUREMENT_REVIEW.md` and its independent recomputation receipt.
