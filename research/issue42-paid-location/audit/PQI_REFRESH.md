# Read-only P/Q/I refresh for #42

Date: 2026-11-29; performed by the separate theory/source reviewer, not the
lookup or direct-native implementation author. No remote research branch or
Issue was mutated by this review. No previous benchmark was replayed.

## Latest published checkpoints observed

| Track | Issue body checkpoint | Measured/implemented source | Body updated UTC | All comments read |
| --- | --- | --- | --- | ---: |
| P / #33 | `94f52885509d9a7ae08798ee3c8f7d790ca2bac7` | `d48efac4d9cd8680fefe8e925ee2285ef158db4e` | 2026-11-29 11:35:33 | 18 |
| Q / #34 | `b2d44bb17dd83dab6396c24504306b1cb71eec11` | `e3044069ffa13af9d0ee42740cb25db460f3d146` | 2026-11-29 10:45:15 | 3 |
| I / #24 | `f069b7c3d36924916228ff1df2b6bf03745fe44e` | final tree gate `b3e9a72532474f62e3a9113552843ffa9e16531a` | 2026-11-29 10:51:58 | 10 |

The latest bodies and complete comment lists were retrieved again during this
review. Q's three comments end at R3, while the later body points to R4; the
later fixed body checkpoint takes precedence. I's continuation #40 was also
read and still points to R9. No later published implemented result was found.
This is a timestamped read, not a promise that remote work cannot advance later.

Remote sources:

- [P issue](https://github.com/nazozero/nazo-state/issues/33), latest
  [comment](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7255212831).
- [Q issue](https://github.com/nazozero/nazo-state/issues/34), latest retained
  [comment](https://github.com/nazozero/nazo-state/issues/34#issuecomment-7254454336).
- [I issue](https://github.com/nazozero/nazo-state/issues/24), latest
  [comment](https://github.com/nazozero/nazo-state/issues/24#issuecomment-7254720972),
  [next issue #40](https://github.com/nazozero/nazo-state/issues/40).

## Fixed files actually inspected

The entire current source texts below were retrieved by exact Git ref, in
addition to reading the current Issue bodies/comments and the inherited C5 audit.

| Fixed file | Git blob SHA returned by connector | Consequence for #42 |
| --- | --- | --- |
| P `research/native-lifetime/theory/DISJOINT_COMMIT_FRONTIER.md` at `94f5288` | `f2337411884fdcce1efce589fe94fec5f0c3b966` | Global expected-View outcome restriction is separate from physical global CAS; descriptor interpretation and reinstallation capabilities need their own lifetime coverage |
| Q `research/identity-projection-round5/theory/PHYSICAL_COST_MODEL.md` at `b2d44bb` | `3464b4f1148e9e2d8a77fd5fdf7184a1a28b1610` | Separate semantic observation, executed work, line support and address dependency; implicit control overhead cannot be dismissed as a theorem's unavoidable cost |
| I `research/issue24-round5/theory/ADAPTIVE-COMPLETION.md` at `f069b7c` | `dc7f4ba695b835cb28a4cf3b1438bd8770d5d4b8` | Condition on the actual observation fiber; preserve current-output and future-cache obligations; finite optimal recurrence is not an implemented cheap planner |

- [P exact source](https://github.com/nazozero/nazo-state/blob/94f52885509d9a7ae08798ee3c8f7d790ca2bac7/research/native-lifetime/theory/DISJOINT_COMMIT_FRONTIER.md)
- [Q exact source](https://github.com/nazozero/nazo-state/blob/b2d44bb17dd83dab6396c24504306b1cb71eec11/research/identity-projection-round5/theory/PHYSICAL_COST_MODEL.md)
- [I exact source](https://github.com/nazozero/nazo-state/blob/f069b7c3d36924916228ff1df2b6bf03745fe44e/research/issue24-round5/theory/ADAPTIVE-COMPLETION.md)

Local inherited files were read at the `1913b57` starting checkout:
`CONTRACT.md`, `theory/RELOCATION_GATES.md`, `theory/OBSERVATION_GATES.md`,
`theory/ARENA_LOCATORS.md`, `theory/CERTIFICATE_REPAIR.md`, and
`audit/pqi-c5-refresh.md` under `research/round5-integrated/`. They are historical
proof/contract evidence; this review does not overwrite their status or timing.

## What can be inherited, and what cannot

P's unique-death ownership partition removes redundant ownership bookkeeping in
its protected-View construction. #42's occupied native slots are the actual V
support and cannot be deleted as though they were that redundant map. The
new P multi-partition note remains conditional and unimplemented; it supplies
counterexamples to fractured descriptor interpretation and delayed installation,
not an accepted replacement for the ordinary callback/guard contract.

Q's physical controls show why one shared representation bit is insufficient as
a performance argument. Exact key equality, arbitrary full-hash collision,
actual relocation, growth, native byte movement and stronger explicit controls
remain mandatory. Its counting-word and implicit-permutation results cannot be
promoted into a claim that the planned direct table is a new dictionary family.

I's current-coordinate theory supports precise observation accounting. It does
not supply an inverse for min, free query planning, or permission to discard
unobserved native objects. The source-envelope derivation in
`../theory/FOUNDATIONS.md` preserves the residual native state and exposes the
precision debt explicitly. Its finite checker is new bounded proof-support
work, not another execution of I's existing 481-row timing campaign.

## Primary-source boundary

This refresh consulted Abseil's primary Swiss Table design and the authors'
POPL 1977 abstract-interpretation page for the specific mechanisms used in the
new derivation. It also checked std's documented NonZero niche and Vec byte
capacity guarantees. It does not claim a comprehensive worldwide priority
search, nor does it relabel flat storage, conservative minima, source-bound
propagation, or packed coordinates as newly invented algorithms. References and
live-document version limits are in `FOUNDATIONS.md`.
