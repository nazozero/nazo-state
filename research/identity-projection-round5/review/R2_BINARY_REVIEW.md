# Actual R2 binary inspection

This review disassembles the **measured campaign binary**, not a separately
compiled specimen. Source is
`eebc84266b024631b0f0bb3d098c53e8f38a846f`; its independently recomputed
SHA-256 is
`8d359e6494ad14e46be5233841f86466422c8dc496eead7ab0bae6f62ffed5ed`, matching
the `c2-native-split` manifest. The artifact was built with Rust 1.100.0 and
`-C target-cpu=native` under that manifest's release profile.

`R2_BINARY_REVIEW.json` records the binary and excerpt hashes, compiler,
disassembler and exact address selections. `R2_SELECTED.asm` preserves ten
compact excerpts decoded from complete function boundaries. Addresses below
are linked-ELF addresses for this binary only.

## Query filtering and exact native reads remain present

The representative free-family u64 timed miss loop, around `0x4a925`, uses
a broadcast followed by one 128-bit and one 256-bit `vpcmpeqw` memory operand,
then combines two `vpmovmskb` results. This compares all 24 u16 lanes. The
compiler has combined the source's three SSE2 comparisons; describing this
native binary as necessarily executing three separate 128-bit loads would
be inaccurate.

A nonzero candidate mask reaches an owner-word load at `0x4a98b`, followed
by the native cached-hash and full-key comparisons at offsets `0x20` and
`0x28`. A zero mask skips the owner candidates but still checks the overflow
head. The overflow loop follows native links at offset `0x30`. Successful
queries retain native value-field loads. In the dependent loop,
`0x4aff7` loads the next index from the returned value; that index selects the
following query address. The intended native dependency has not been
optimized away.

The actual Swiss timed miss loop also retains vector filtering: around
`0x452c3` it loads a 16-byte control group, uses `vpcmpeqb` and a mask
register, then loads the matching Box owner and compares its cached hash and
full key. It is not a scalar or repeatedly rehashing substitute for the
mature table. No pointer-family decoder appears in the inspected free-family
read function.

## Projection genuinely bypasses a native routing load

In eager reserve, the main-owner loop loads `Node.hash` at `0xe1ca5`.
Retained-window reserve instead branches at `0xe2ab7`: the projected route
uses tag loads, masks and shifts at `0xe2ab9–0xe2aef`; the native fallback's
hash load is at `0xe2b00`. The split route therefore can bypass that
dependent native hash access in the actual release binary.

The pointer variant calls the future-home decoder before draining the old
owner slots (`0xe39bd`). Its helper reads the quartet's existing owner words
and passes address values to the family decoder. The projected owner loop
then combines that decoded bit with tag bits. The explicit variant extracts
the corresponding bit from its saved header word, around `0xe5295`, with no
permutation decoder. Both retain native cached-hash reads in overflow and
paid-refinement paths. This is a branch/path finding, not a statement that
the whole operation touches no native memory.

## An avoidable implementation cost survives in the old-tile loop

The normal reserve-loop body for the owned `old.into_iter()` traversal
contains repeated vector transfers of the old tile through stack locations.
For the retained-window symbol, `0xe2910–0xe2a2e` includes those transfers
and a `memcpy` call at `0xe29ae` with a length argument of `0x138`, or 312
bytes. Corresponding staging is present in the eager and pointer/explicit
reserve functions as well. This is unrelated to copying native values;
the copied aggregate contains owner handles and header/iteration state.

Static inspection establishes that this path is emitted. It does not provide
an executed-byte count, a cache-traffic count, or the share of elapsed time
spent there. Allocation, destination initialization, placement and drop paths
also remain. Nevertheless, it identifies a concrete removable cost before
rejecting the representation's theoretical native-read benefit.

The minimal proposed correction drains handles through `old.iter_mut()`
instead, keeping old tiles in their allocation. It must be applied to every
projection variant, verified for ownership and exact semantics, and measured
under a new source identity. R2 remains evidence for the old implementation;
its timings must not be relabeled as results of that correction.

## Interpretation boundary

Disassembly proves generated operations and control dependencies in this
binary. It cannot show whether a load hit cache, whether a branch was
predicted, how much memory-level parallelism occurred, or how many cycles
each path retired. The missing PMU/physical-host gate remains unchanged.
The next experiment should distinguish the iterator artifact, the family
decoder's compilation strategy, and the implicit representation's necessary
maintenance work while retaining the packed-bit and lean Swiss controls.
