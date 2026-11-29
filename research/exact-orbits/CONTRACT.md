# Exact physical representation and controlled orbits

Issue: https://github.com/nazozero/nazo-state/issues/26
Date: 2026-11-29, Asia/Shanghai.
Branch: `research/exact-orbits-issue26-20261129`.
Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.

## Model and scientific objective

Study exact physical representations, implicit identity information, closed
families and controlled state evolution. Mathematical discovery, constructive
algorithms, prototypes, mature algorithms and engine integration are distinct
gates. A slow correct construction or a narrow new theorem is useful evidence.

The inherited strict model has m slots, U residues and two exact keys per
residue. Each occupied slot holds only a residue and opaque payload; empties
are canonical. A fixed decoder recovers the complete exact identity assignment
from the visible arrangement. Payload bytes cannot serve as metadata. All
legal insertions, deletions, exact queries and value replacements are retained,
including repeated residues and low occupancy. Movement counts surviving exact
identities, not only residue changes. Completed operations are sequential and
atomic in this first model; concurrent intermediates and crashes are separate.

Each extension explicitly charges slack, selectors, decoder description,
initialization, recovery and movement. No claim about all models follows from
one failed model, timeout, proof cap or absent layout. No worldwide novelty
claim follows from novelty within this repository.

## Frozen inherited evidence

- #3: `5fc11dd75f7d51daad150d85bee7c238cb87e671`,
  `research/data-layout`: K4, identity/movement and last-hole proofs.
- #16: `01e9e2854fe21bc0289307db580907ab8b51921b`,
  `research/round2-math-foundations`: exact finite model, SAT anchors, S4/V4
  relaxation and qualified uniform-rank-equivariant negative theorem.
- Parent #21: safety-game interface and source provenance, fixed above.
- #19 remains independent. Its live branch, workspace, Issue and H=5 search
  are out of scope; only its already frozen `1b5bcdf...` may be referenced.

## Initial falsifiable hypotheses

H1. The inherited positive families admit complete successor certificates,
and a finite safety kernel can certify elimination layers for negative games
without trusting the search procedure. This is validation infrastructure,
not a claim of an original safety-game algorithm.

H2. A charged slack/selector or controlled exchange orbit can supply a new
closed family beyond the inherited S4 full/face subsystem. Any positive
candidate must support all requests in its explicitly declared universe;
partial closure is retained as partial, never reported as full success.

H3. Structural conditions on the fibers of a decoder can yield constructive
closure and movement bounds that do not require enumerating every history.
We will distinguish unavoidable information from avoidable construction work.

## Implementation and isolation

Exact Rust 1.100.0, Edition 2024, safe Rust and standard library for prototypes.
Independent Python finite checkers are allowed and are identified separately.
Root alone commits, pushes and updates #26. Subtasks write disjoint `games/`,
`orbits/`, and `s4/` directories. All writes stay in this new research directory.
No production changes, original-researcher edits or automatic main merge.

Before costly runs, save the hypothesis, sources, exact command, budget and
recovery action. Initial individual searches have a 45-second limit; timeout
means unknown. Preserve compact evidence and minimal counterexamples; regenerate
large derived state spaces. Do not run engine timing benchmarks at this stage.
