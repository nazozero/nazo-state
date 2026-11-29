# Primary-source review plan

Issue #29, fixed parent e4743a0748e783bebbd7746edddb78c878ee7ef4.
Scope: immutable parent audit plus public primary literature only. No other active
research branch or workspace is read. Root owns commits and Issue updates.

Questions: distinguish irrevocable online chain partition from per-insertion
recoloring; identify the known width-two serial decomposition; identify prior
persistent concatenation and causal-history compression; audit whether a new
structural restriction provides a stronger supported capability.

Bounded search: Felsner original; online recoloring; persistence/ropes; tree and
interval-tree clocks; Timely/Naiad and Taurus/SiloR. No benchmark or long solver.
Every external assertion will have a source and an explicit reading scope.
Missing literature is not evidence of priority. Generic parity/component flips,
immutable expression DAGs, antichain boundaries and WAL ordering are prior art.

Next action: finish exact model extraction and give root a hostile cost review
of its persistent two-chain expression candidate.

## Independent sharp-recourse audit

Candidate from math subtask (not accepted by this reviewer yet): for r>=1,
two fixed-named streams admit an online strategy for every up-growing width-two
input of at most 3r+2 events, but some 3r+3 input forces >r old recolorings.
Equivalent claimed horizon optimum: floor(N/3) for N>=4 (N<=3 has r=0).

Independent acceptance method: enumerate legal incoming predecessor ideals by
bitmasks and direct pairwise comparability; derive valid two-color assignments
by graph bipartition, not the candidate's component transition code. Use exact
finite minimax for N<=6 first, per process hard timeout 55 seconds. Check the
candidate rule independently against every legal naturally labelled poset for
N<=8 if within the same budget. Retain limits as limits, never as verdicts.
Recovery: sources/independent_recourse.py plus saved JSON receipt. No timing
benchmark. First reason about mode switches, suffix-only transitions and
identity/stream semantics before numerical enumeration.

## Frozen cuts and untagged-threshold follow-up

The exact recourse checks completed; their receipt is retained. The next
bounded task audits the team's frozen-prefix/uncolored-tail representation,
especially old-prefix rebasing, mixed joins/meets, raw endpoint validation,
and honest comparison with the known adaptive two-chain cover. The existing
Rust implementation may be read but only sources/ files are written here.

New candidate to attack before adoption: represent a chronological Prefix(k)
by equal numeric thresholds (k,k), permit noncanonical thresholds, and retain
only immutable principal two-word vectors. Obtain parents by vector maximum;
set the fresh coordinate(s) of the new event to its global arrival ID. Test
membership and max/min ideal algebra independently. Raw vector equality or
inclusion is already known to fail for arbitrary generated ideal encodings:
a=(1,1), independent b=(0,2), meet=(0,1) denotes empty, like (0,0).

Recovery: this saved plan plus sources/untagged_thresholds.py, its JSON receipt,
and FROZEN_CUTS_REVIEW.md. A run must use a 55-second process timeout. Enumerate
all width-two ideal extensions through six events and complete all-ideal
max/min checks at each state; retain limits if exceeded. No speed benchmark.

Completed: tagged review saved as FROZEN_CUTS_REVIEW.md; generic adapter proof
and precise known/re-derived boundary saved as ADAPTIVE_CLOCKS.md. The finite
checker passed all 632 prefixes through six events, including generated-domain
saturation and raw-input/alias negative controls. Source audit is frozen for
the root checkpoint; no additional broad search or optional solver is planned.
