# Compiling the same native pointer family after hardware feedback

This step follows source checkpoint `eebc84266b024631b0f0bb3d098c53e8f38a846f` and its C2 measurements. It does
not revise their source or replace unfavorable observations. The original
MODE4 and its 79-row reference controller remain available. MODE6 changes
the controller implementation while preserving the admitted physical
family, chosen transition and tie order for the same address state/request.

## Why the new experiment is needed

The transparent controller decodes pointer ranks by searching the inherited
family, then searches candidate successors in increasing move budget and
the fixed row order. An expensive prototype using that search does not prove
that the search cost is intrinsic to the representation. Only 46 normalized
states use distinct native addresses. Those states and their exact selected
successors can be compiled once.

This is implementation specialization of an already proved finite family,
not a new lower-bound theorem or a claim to invent table compilation. Its
purpose is to separate dynamic decoding/search overhead from physical owner
movement, tag maintenance and the complete native dictionary path.

## Exact compiled representation

`theory/generate_pointer_compiled.rs` invokes the unchanged reference
controller. A quartet's signature is a base-five integer: zero denotes an
empty slot and each occupied digit is one plus the rank of its live native
address among the quartet. The resulting tables are:

| Table | Entries | Entry width | Payload bytes |
|---|---:|---:|---:|
| Signature to state and home bits | 625 | 2 bytes | 1,250 |
| State × new-address rank × home insertion plans | 46 × 5 × 2 | 2 bytes | 920 |
| State × removed slot plans | 46 × 4 | 2 bytes | 368 |
| **Total** | | | **2,538** |

Invalid signatures and requests have an explicit sentinel. A valid packed
plan contains the same ordered source-to-vacancy transfers and insertion
slot selected by the reference. It adds no per-cell metadata and does not
change the query tag, overflow handling, native allocation or capacity
window. The finite state/table lookup is not free: ranking comparisons,
dependent table accesses, bounds/sentinel checks and plan unpacking are
part of the executed cost.

The table total is global immutable **payload** size, exposed as
`POINTER_COMPILED_TABLE_BYTES`. It is not the whole binary's read-only data,
code or linker-padding footprint. The benchmark binary retains the naive
controller for its control mode as well. Actual machine-code and section
size evidence must distinguish these quantities.

For arbitrary distinct addresses, order-preserving relabeling leaves their
rank signature and the new address's insertion rank unchanged. Therefore
the compiled decision matches the reference decision for every admitted
numeric address set once it matches every normalized state/request. The
reference's state closure and survivor-move bound then transfer unchanged.
Exact keys or fingerprints are never substituted for live pointer identity.

## Common migration implementation correction

All modes now drain the old tile vector through `iter_mut()` and
`owner.take()`, instead of moving each complete tile by value through
`into_iter()`. The old vector is dropped after its owners and overflow chains
have been drained. This removes the source-level whole-tile temporary that
the earlier compiler artifact exposed; an inspection of the newly built
binary is still required to establish the changed machine path.

The correction applies equally to every mode and is not credited to the
pointer family. It can also change where clearing writes occur, so its
effect on total hardware cost must be measured. New-source controls must be
remeasured together. C2 rows remain tied to C2 source and cannot be used as
unchanged controls for this revision.

## Validation

Rust 1.100.0, Edition 2024:

- All **16 library tests** pass.
- Strict **all-target Clippy with `-D warnings`** passes, including the
  completed benchmark target at this gate.
- Compiled and reference plans match for every one of the 46 admitted
  normalized states, all valid new ranks/home bits and removals, using two
  independent address alphabets including extreme numeric addresses.
- A separate 4,000-step native `Box` address/reuse test compares each chosen
  compiled plan to the reference and checks decoded bits against an
  independent address-to-bit map.
- Public-API differential tests now cover seven modes with **168,000
  generated operations**, in addition to complete-hash collisions, arbitrary
  keys, non-Clone lifetime, panic staging, SIMD masks, window exhaustion,
  resize, address stability and spill-promotion accounting.

`compiled-integration-receipt.json` binds the code/generator/test hashes for
this validation. It is correctness evidence, not a timing report. The new
benchmark should include construction with reservation, a preallocated
single split, sustained delete/reinsert and query/candidate measurements.
The unchanged physical move sequence can still lose to the explicit-bit
control even if compiled decoding is substantially cheaper.
