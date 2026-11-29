# Exact physical representations and controlled dynamic families

Research task: [Issue #26](https://github.com/nazozero/nazo-state/issues/26).
Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch: `research/exact-orbits-issue26-20261129`.
Rust **1.100.0**, Edition **2024**. No production changes or main merge.

## Main result

A complete 79-state normalized four-slot family encodes the hidden home bit
of every exact `(residue, home)` identity in the physical arrangement. It
preserves opaque payload association, includes repeated residues and every
occupancy, and is closed under all legal insertions/deletions using at most
**two survivor relocations directly into vacancies**. It needs no mutable
origin selector and no reserved fifth slot.

The inherited rank-lifting theorem extends it to every ordered residue
universe. A proved Cartesian product gives **4B slots and full 4B capacity
for every fixed B**, sharing one immutable 316-byte family table. At most
one block changes per request. Finding an exact key currently scans O(B)
blocks; the movement bound is independent of B. The inherited four-slot
rank-equivariant one-move obstruction and this construction give a sharp
two-move threshold for that four-slot model, not for all larger structures.

Read the [Chinese scientific report](REPORT.zh_CN.md) and the complete
[rank-family and product proof](orbits/RANK_TWO_THEOREM.md).

## Other accepted results

| Result | Complete evidence | Scope |
|---|---|---|
| Safety kernel recovers K4's 151-state invariant from all 163 endpoint-valid layouts | [Kernel and controls](games/README.md) | Independent reproduction of inherited K4, not a new K4 construction |
| One charged selector bit permits one-move full-capacity dynamics on four residues | [Finite selector theorem](s4/THEORY.md), [independent review](games/SELECTOR_REVIEW.md) | 862 complete physical states, 782 winning; finite numeric universe |
| Adjacent one-bit decoder has full static coverage but no winning state | [Complete negative certificate](s4/selector-negative-certificate.json) | Eight elimination rounds; initial empty loses within four requests |
| Exact record-local selector/capacity formula | [Parameterized theorem](SELECTOR_CAPACITY.md), [review](games/CAPACITY_REVIEW.md) | Binary homes, arbitrary universes, d>=1: S_min=ceil((c+1)/(m-c+1)) |
| H-home canonical separators | [Written proof](orbits/SEPARATOR_THEOREM.md) | m-H+1 capacity, bounded movement; secondary unimplemented control |

## Verification entry points

The [orbit runbook](orbits/VERIFY.md) rebuilds the native-value prototype and
checks the accepted family without a solver. The accepted final family has
273 concrete four-residue states, 163 logical sets and 1,704 changing
requests, with an explicit complete successor certificate. Native checking
covers 8,190 requests, including borrowed gets and exact old-value returns.
The block-product prototype also passed 80,000 requests for B=1,2,4,16.

The independent safety checks are documented in [games/README.md](games/README.md).
For the selector-capacity theorem, run:

```bash
python3 research/exact-orbits/check_selector_capacity.py
```

All positive acceptance checks use the standard library; Z3 is only needed
to repeat historical discovery, not to verify the retained construction.
No checked UNSAT verdict is claimed for the restricted zero-bit search.
Read [prior-art boundaries](PRIOR_ART.md), [research contract](CONTRACT.md),
and [recovery/next actions](RESUME.md). Issue #26 holds the latest immutable
checkpoint SHA.
