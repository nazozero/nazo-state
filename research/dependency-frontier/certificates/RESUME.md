# Certificate subtask checkpoint

Files: PLAN.md, THEORY.md, SOURCES.md, check_certificates.py, checks.json, RUST_REVIEW.md.
Parent fixed checkpoint: e4743a0748e783bebbd7746edddb78c878ee7ef4.
No original researcher branch or workspace was read or modified.

Reproduce (Python 3 standard library, short finite check):

```bash
python3 research/dependency-frontier/certificates/check_certificates.py
```

Accepted finite output: 407 naturally labelled posets through five events;
12,130 portal interfaces; 945 frozen-base factorizations; 447,321 exact historical membership checks; 160,432
positive portal necessity cases; 138,856 chain-run cases; 729 durability state
assignments / 4,374 root checks; 5,040 flush/publication cuts; 20 independent
append interleavings. No hardware performance claim.

Key results: exact portal signature quotient; necessary seal condition; precise
positive portal set lower bound; stable immutable roots + arrival-ID cuts;
dependency-local incremental durability obligation; explicit negative controls.

Next executable action: integrate root's width-two Run/Concat Rust construction
and compare its emitted certificates / dependency records to this set-based
oracle. Any claim about recovery of native payloads needs actual effect bytes
and framing, not only expression nodes. Keep exact historical query semantics
separate from Taurus's conservative dependency recovery compression.


## Later refinement: permanent cuts

FROZEN_CUTS.md proves a representation refinement that removes expression-root
depth from exact certificate operations. Dense rows give constant query/merge
work and O(N+D) total construction; immutable uniform runs give logarithmic
queries/merges and at most two logical records per nonuniversal arrival.
check_frozen_cuts.py and frozen-cuts-checks.json contain independent finite
acceptance, including partially staged old-certificate membership.
FROZEN_RUST_REVIEW.md records the separately reviewed Rust source identity.
Do not conflate these new artifacts with the preserved expression-DAG checks.
