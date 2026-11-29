# Accepted analytic obstruction: scope, evidence and recovery

Date: 2026-11-29. Status: **proved within the stated finite/rank model, by a
self-contained analytic argument with two separate team reviews**. There is no
claim of external academic priority certification, Lean/kernel replay, engine
performance improvement, or successful native SAT proof.

## Exact statement and accepted manuscript

Read RANK_THEOREM.md, SHA-256
`56029b285e6d8e9b123101035628aa03b49919a9f8041cee81d62b03d1d6522a`.

Its finite theorem rules out pairwise decoder-disjoint, nonempty full families
for all16 home words and partial families for all8 home words, when every matching
insertion and deletion has a successor changing at mostone survivor position.
The contradiction uses only all-distinct residues and occupancies3/4.

Its representation corollary requires FOUR fixed physical slots, at leastFOUR
distinct residue values, one hidden home bit PER RECORD, immutable visible
residues, opaque values, no extra origin metadata/history channel, complete
legal-operation support, and uniform rank-equivariant active membership.
The last hypothesis means all increasing relabelings of finite used residue
subsets preserve membership. It is not silently assumed for arbitrary programs.

The finite theorem is independent of the earlier CNF and singleton normalization.
The rank-coupled m4/u4/d1 candidate is therefore analytically impossible. The
uncoupled finite m4/u4/d1 question remains open at this checkpoint. A separately
reviewed Ramsey extension will be saved next; it must keep its finite threshold
and infinite-universe statement distinct from this local proof.

## Proof architecture

1. Extreme insertion/deletion vectors force at leasttwo homogeneous full/partial
   layouts. Classifying the23 relative second permutations leaves three adjacent-
   transposition cores, with their forced partial pairs.
2. A common partial radius1center permits at mosttwo homogeneous full layouts.
   Nonminimal groups would require at least25 of the24 full visible permutations.
3. Edge cores force an extra balanced-word layout and also exceed24. Both
   homogeneous cores must therefore be middle cores.
4. Mixed partial010/101 and full0110/1001 multiplicities exhaust all24 full
   permutations. Eight words need exactlytwo layouts, eight exactlyone.
5. Unique alternating full words0101/1010 force a two-vector middle partial
   family. Of the four possible0100 layouts, two are already required by0110 and
   a third is already0101. At mostone remains, contradicting the requiredtwo.

All uniqueness statements are derived, not search restrictions. The proof never
assumes a single layout per logical set. Both insertion and deletion closure
are essential. Exact old identities are compared before any rank renumbering.

## Independent review and correction

- RANK_THEOREM_REVIEW.md: complete analytic dependency and noncircularity review.
- RANK_GEOMETRY_REVIEW.md: a second full-chain review and coordinate-audit mapping.
- EDGE_CORE_REVIEW.md and MIDDLE_CORE_REVIEW.md: separately frozen intermediate
  reviews, retained with their historical scope statements.
- reviews/rank-theorem/final-rank-independent-manifest.json and audit-manifest.json:
  exact source, manuscript, compiler, output and review identities.

The algorithms reviewer found one missing scope qualification: a representation
universe must have at leastfour distinct residues. The author corrected exactly
two sentences and both reviewers rebound acceptance to the hash above. Earlier
review bindings are retained with explicit pre-universe-qualification filenames;
they are not the current acceptance record. No finite-theorem step changed.

These are independent analyses within this research team, not external journal
peer review. The complete theorem has not been translated into Lean. The later
Ramsey source audit must not be misrepresented as a formalization of this proof.

## Rust evidence and trusted boundary

All new audit programs are safe standard-library Rust1.100.0, Edition2024.
Root rebuilt the two terminal audits with -D warnings and reproduced their
outputs byte forbyte. One checks all576 ordered partial pairs plus24 alternating
and candidate-set cases. The other independently checks all576 full A/B pairs,
finding24 admissible pairs and the same collision in every physical normalization.

The negative inference control explicitly shows that local closure with a
middle partial pair does NOT by itself force both candidate0110 layouts. The
proof correctly obtains that multiplicity earlier, before using both occupied
permutations in the final contradiction. See reviews/rank-theorem/root-replay.json.

The large coordinate table is losslessly archived as coordinate-results.json.xz;
coordinate-archive.json records raw/archive sizes and hashes. All earlier core
and common-center tables remain in reviews/homogeneous/.

The valid21-case, then11-to4 middle-orbit normalization is preserved as research
history in case-normalization.tar.xz. No case solve was launched: the universal
analytic contradiction made it unnecessary. These case reductions are not
premises of the accepted proof.

## Historical computational outcomes remain unchanged

The earlier unrestricted proof run hit its32MiB limit; its witness-only run
exhausted300s; both rank native-proof runs hit32MiB. They remain no-verdict runs.
Their unchecked prefixes are preserved, not promoted to UNSAT certificates.
The145 RUP checks still establish only redundancy of those clauses.

The new negative result comes from the independently reviewed analytic proof.
Varisat and its unsafe-containing dependencies are not dependencies of that
mathematical proof or of the standard-library coordinate audits. No production
source was changed and no branch was merged.
