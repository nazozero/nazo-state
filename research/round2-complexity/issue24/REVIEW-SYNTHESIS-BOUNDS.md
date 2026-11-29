# Independent synthesis and recovery review

Date: 2026-11-29, Asia/Shanghai. Reviewer: `independent_bounds`.
This is a read-only mathematical, cost-scope and evidence-attribution review
of the C19 theory package. No mathematical checker, Rust test, compiler,
formatter, linter or benchmark was executed for this review. The reviewer
did not change the four documents below.

**Disposition:** accepted for the stated models after the recorded wording
corrections. The proofs and executed witnesses remain separate evidence
categories. C19 publication and its actual remote commit identity are the
coordinator's subsequent step, not an outcome asserted by this review.

## Reviewed document identities

All paths are relative to `research/round2-complexity/issue24/`.

| Document | SHA-256 reviewed |
| --- | --- |
| `STAGE-REPORT.md` | `6c116ab4c35991361fe54e4db7bf8e5b351fcbed2c9a9244db43360169bc052c` |
| `NEXT.md` | `aaaa38a62b39317ae0d619f794bcf5696c7a57d84aa7841b60ed5823dbe870a9` |
| `RESUME.md` | `51e75d570bbc32f2229dc3afcad2380dcf76691a250f3a5365f7943a06ffd201` |
| `HIGHER-FRAME-RIGIDITY.md` | `57b962d213c0f7070702fa482593fd817e42b9a682ff45aef994757bee5fa758` |

The reviewer also read `REVIEW-THEORY-ROOT.md` to check the stated division
between collaborative authorship and independent validation. Root's own
contributions to the entropy and one-probe arguments are explicitly excluded
from its independent-review claims. This reviewer authored the partition
migration and multiple-period reports; their independent mathematical reviews
are the other researchers' reports, not this synthesis check.

## 1. Mathematical and cost scopes in the synthesis

The summary distinguishes the current observation rank from the complete
future-observation signature. Its bilinear derivative closure and compatible
orbit statements retain the fixed mixed matrices and count any value-dependent
basis description. The full cyclic point-update interface still distinguishes
the complete raw pair; the periodic residual is never substituted for that
entire logical state.

The periodic coefficient formula retains the ordinary base product and its
upper-half carries. Its dimension/update/query result is specifically for
the fixed background subsystem. The full high arrays, current defect support,
map operations and source reads remain charged. The active-coefficient
construction is correctly described as proof-only after C17: the executed
Rust periodic module has fixed coefficients.

Migration rank deficit and raw coordinate traffic are reported separately.
The weighted partition theorem's old coefficients are nonzero, and the
periodic formula's active-source count is one or two. Aggregate recovery does
not include the cost of reconstructing a changed defect template. The summary
does not present the structured polynomial-time plan as a solution of the
general coset-leader optimization problem.

The finite-field locality conclusions count fixed `Q`-valued cells and all
persistent state. Bounded representation multiplicity is explicitly distinct
from observable logical information and from event-history length. The
covering rigidity retains the short-dependency hypothesis and allows
per-coordinate symbol permutations over larger fields.

### Periods three and four

Substitution gives `g=1`, `R=6`, `ell=12` and `S=7`. The table's entries are
correct:

* The twelve-fold representation changes one cell and reads four values for
  a period-three query or three for a period-four query. Its claimed optimum
  concerns one-write storage and reachable cardinality, not a general optimum
  for query cost among every nonlinear one-write decoder.
* The six-cell minimum linear representation has a requested fold requiring
  six probes under the two-change condition. The companion theorem applies
  specifically over GF(2), with a linear encoder, coprime periods at least
  three, no uncharged source information and one-bit probes. Adaptive
  nonlinear query computation is permitted; nonlinear encoders are not
  covered.
* The seven-cell all-bin representation changes two cells and answers every
  query with one probe. Its one-probe space and update lower bounds use fixed
  public parameters and charged routing information.

The one-extra-cell conclusion retains all of those binary/linear hypotheses
for its forced-long-query side. The period-two counterexample and the open
nonlinear case are stated. These are proof substitutions, not new test results
or a complete Pareto frontier.

## 2. Independent check of the higher-frame addendum

The face-overlap proof covers disjoint axis pairs, one common axis and equal
axis pairs. Equal-pair faces cannot share both edges of one orientation unless
the translation is zero or `2e_i=0`; the latter is excluded by `L>=3`. Sharing
one edge of each orientation would require a nonzero translation to be both
`+/-e_i` and `+/-e_j`. Distinct coordinate axes prevent this. The argument
includes wraparound at `L=3`.

Thus another face cancels at most one of a selected face's four distinct
nonzero boundary entries. At most three other faces cannot cancel all four,
proving independence of every four or fewer face columns over every field.
Vertex columns have only the full-support constant relation, and the two
logical factors separate any mixed relation. This supplies the previously
missing short-dependency hypothesis without a characteristic restriction.

The full-native extension is also valid. The positive-axis torus edge graph
is simple at `L>=3`, so two vertex stars share at most one edge. A native
coordinate overlaps at most one support entry. A selected face or vertex
star therefore cannot be cancelled by at most three other expanded
directions; native-only directions are independent coordinate units.

Applying the already reviewed covering rigidity gives the stated minimum
one-write classification and representation counts. The exact variable-cell
raw-read bounds are `2(d-1),2` with fixed backgrounds and `2d-1,3` after
including every native update. The displayed coefficient arrays attain them.
Fixed-background correlation is affine on the compatible logical family and
has exactly `nnz(p)+nnz(q)` nonzero generator coefficients, so its variable
read bound applies there.

The addendum explicitly **does not** transfer that affine-correlation argument
to full native state, where `x^T T_s y` is bilinear. Mutable correlation caches
still require their own update writes. Immutable background/table probes and
preprocessing are separately charged. No new finite verification is claimed
for this addendum.

## 3. Actual evidence attribution

The reviewer read the evidence blobs from the two specified evidence commits,
without invoking their recorded commands:

| Evidence commit | Recorded source | Confirmed outcomes |
| --- | --- | --- |
| C16 `98b754b71b2f4b9fa478ea56052f30a8b81b4c95` | C15 `544862f8652e6e9621567d6999e9c80831fbe036` | Seven commands passed: nine Rust tests, three mathematical checkers and the declared integration gates |
| C18 `d84ecd9934f1c9e827fa2a0bc98a19f7892116d9` | C17 `d0cb1cee6681e01f514675144830251485543613` | Six commands passed: four new Rust tests, nine earlier tests filtered out, two new mathematical checkers and integration gates |

The second evidence file contains the claimed 13,692 weighted cases, 140
periodic cases, 76,504 read-set decisions, 202,070 decoder checks, nine
higher-frame matrices, 156 translation checks and 343 path/gauge cases.
The 34,880 binary periodic initial-state count is the assertion in the
successfully executed new Rust exhaustive test. These counts retain their
different meanings; they are not combined into a fictitious homogeneous
experiment count.

The five C19 theory documents are correctly labeled proof-only. Earlier
execution does not certify new mutable-coefficient code, covering algorithms,
the two-write rigidity theorem or the higher-frame addendum as executed
features. The general statements rely on written proofs and independent
review. No hardware speed, concurrency, durability or native transaction
result is inferred.

## 4. Corrections incorporated before acceptance

The coordinator made and this reviewer checked three wording corrections:

1. High-array moves and borrowed low-array inputs are now attributed to the
   cyclic and periodic modules. The Hodge module instead reads borrowed sparse
   background inputs; all three have lazy current-value queries.
2. The no-rerun statement now covers prior candidate tests, mathematical
   checkers and historical experiments. It explicitly allows the changed
   crate's required compiler, formatting and Clippy integration gates, which
   are visible in both actual evidence records. `NEXT.md` uses the same
   distinction for future concrete changes.
3. The source-probe argument is identified as a zero-input execution-path
   argument, avoiding the ambiguous phrase "zero-execution".

## 5. Recovery and remaining scope

The current recovery header is C19, with C17/C18 still the latest executed
source/evidence pair. It marks old source-freeze instructions as historical,
states that no new execution is queued, links all five theory documents to
their review records, and requires checking the actual published C19 identity
against the remote branch on recovery. Draft-submission wording retained in
individual proof files is explicitly distinguished from their subsequent
review acceptance.

The newly resolved higher-dimensional short-dependency question is identified
as resolved rather than copied into the active backlog. The next work targets
nonlinear or controlled-redundancy constructions, combined aggregate/defect
migration, richer algebra and an explicit native transaction model. `NEXT.md`
does not claim an unobserved background process is running. Session or
checkpoint boundaries are not treated as completion of Issues #24 or #19.

This review stays inside the #19/#24 investigation. It does not inspect or
revalidate other contemporary research directions and makes no new claim of
literature priority. The preserved production and #22/#23 boundaries remain
part of the documented recovery contract.

