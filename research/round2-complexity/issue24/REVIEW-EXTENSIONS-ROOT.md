# Root review of the second source freeze

Date: 2026-11-29, Asia/Shanghai. All new checks are still unexecuted at
this review. Root did not author the three mathematical constructions or
their finite checkers and independently read their complete statements,
proofs and executable source. Root integrated the new public module and
authored `scripts/run_extensions.py`; its separate static review was supplied
by the future-observability researcher.

## Reviewed identities

| File | SHA256 |
| --- | --- |
| `PERIODIC-QUOTIENT.md` | `c0f643bee61a22a870f86471accbf98b0c977c1df79b89d448e1c8c21470a9eb` |
| `PERIODIC-TRANSITIONS.md` | `5dacfd5a66edb2be7f5e6c5df85e35fd01443c32efd76b1bc698bbdd08b9bde5` |
| `HIGHER-DIMENSIONAL-FRAMES.md` | `5dd4030432cf7b8ed469ea0003e98e140e2a129d5b46905f3770e194408e8aa6` |
| `prototype/src/periodic.rs` | `8390bb8531c67127494fc95cfb81409f4e8a36b30caff286579672e6bc240216` |
| `scripts/verify_periodic_transitions.py` | `9a5be2e3292af87b90ee13427caa34c556b0b60c7ea8243f1b07d80f44965cd3` |
| `scripts/check_higher_frames.py` | `962013a47c0d1c7b32d2f9da9dc23df42fce51cd6bf15301aa699eba55537ba3` |

The checkers were moved from staging without byte changes. The source-freeze
commit and evidence manifest bind these paths to their final locations.

## Accepted constructions and precise scope

The periodic algebra follows by expanding the square-zero identity and
separating ordinary products from quotient-ring products. The ordinary mixed
terms must pass both a range test and a divisibility test; the Rust source
does so. The folded high-array term uses a different cyclic index. Every
ordinary low/high mutation preserves the defect and aggregate identities,
even when defects become dense. Zero coefficients, d=1 and d=q are explicitly
covered. The per-query read/visit bounds count the two fused uses of each
defect once, while retaining both arithmetic contributions. The claimed
minimum dimension is that of the fixed periodic residual, not the full
future-observable raw state.

The partition theorem's two-coordinate perturbation proves necessity on the
zero execution for adaptive exact algorithms. Its equal-normalized-column
completion proves sufficiency. Old and new partition rows intersect in the
space of component-constant vectors, independently of characteristic. The
periodic overlap count then yields both delta=e-g and tau=v*q*(1-g/e),
with different meanings and a concrete optimal decoder. Changing the factor
coefficients requires regrouping normalized columns; it is not licensed by
the unchanged-coefficient formula. Explicit defect migration is a further
cost, even if aggregate rescue is optimal.

The higher-dimensional proof constructs the circle split over every field
and tensors its explicit contractions. It does not assume a real orthogonal
decomposition or invertibility of the side length. The projective-direction
count requires L>=3 and the two factors occupy distinct logical blocks.
The one-write lower bound charges the full persistent state in fixed field
cells. The graph-flow and face-strip bounds apply to explicit supports;
neither excludes an implicit representation with a different cost profile.

## Independent finite-check audit

The partition checker obtains feasible read masks by adjoining unit rows and
testing target rowspace containment, separately from the proposed normalized
column grouping. Its elimination handles zero rows and the inactive-factor
width-zero case. Three nonnegative cost patterns include zero-cost probes;
the optimum is weighted cost, not the number of probes in that case. The
decoder checks algebraic reconstruction; its Python loops are not a claimed
optimized cell-probe implementation. The periodic proof separately gives
the loop order that skips unread positions and charges O(d+e+tau) work.

Root independently counted 4,196 exhaustive binary partition/target cases
and 368 deterministic weighted-field cases, each with three cost patterns.
The periodic set contains 104 active and 36 inactive cases. The declared
76,504 read-mask decisions and 202,070 raw-vector decoder checks follow from
these loop bounds. These are prospective scope counts, not successful run
results at this checkpoint.

The higher-frame checker assembles incidence and boundary matrices from
oriented cells and compares the sparse formula with the raw correlation.
Its revised test potentials have nonzero boundary and coboundary in every
tested field. The nine matrix cases check 156 translations in total. Its
route/amplitude loops cover 343 cases and every constant gauge in each case;
the proof establishes that those gauges exhaust explicit face repairs.
No finite sample is described as an exhaustive proof for arbitrary dimension.

## Driver and review corrections

The future-observability researcher statically verified the new driver's
source identity gate, exclusive output, exact Rust version, periodic-only
test filter, integration-only Clippy and process-group timeout. A suggested
evidence fix was applied: if a post-command identity/selection/JSON check
fails, the final command is marked failed rather than left running. The
driver source SHA256 is
`a92dba550898a97fa117331d48a7491dc5c32c6070be914c5fa2e4a654acc386`.

The higher checker's original GF(2) sample degeneracy was found and repaired
before execution, as recorded in `REVIEW-HIGHER-FRAMES.md`. All reviewed
mathematical/source hashes above match the current files. No unsuccessful
runtime experiment is hidden by these static corrections. Format and Python
syntax preparation are not reported as candidate correctness execution.

## Disposition

Accepted for publication and the one bounded execution described in
`EXTENSIONS-VALIDATION.md`. The general results rest on their proofs and
review, supplemented by any later finite evidence. No novel-general-
convolution complexity claim, hardware speedup, main merge or complete
transaction engine is inferred. The coefficient-language and one-write
equality investigations continue in separate proof-only documents.
