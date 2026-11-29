# Research journal

## CP0 — intake (2026-11-29)

- Created issue #16 and independent branch from verified baseline
  `306d40af3cbf2fa591ddc7735064078ce2000903`.
- Acquired first-round immutable checkpoint identities; no other concurrent
  round-2 candidate has been consulted.
- Started three public-source-only audits (Millennium, other math/formal proof,
  and data structures/complexity). No claims are accepted from search snippets.
- Baseline declares Edition 2024 and Rust 1.95 minimum. All work here will use
  exactly 1.100.0 without changing historical baseline code.
- Runtime initially has no Rust or Lean toolchain. Official Rust 1.100.0 manifest
  responds successfully; installation and exact version verification are next.
- No experimental results yet. Recovery instructions are in RESUME.md.

## CP1 — frozen baseline, source audits and mathematical screen

- Read first-round final reports/failures at immutable commits; deductions and
  non-repetition rules are in FIRST_ROUND.md. Inspected baseline lookup, sweep,
  declared-key transactions, durable wrapper and group publication source.
- Official Rust installed and verified: rustc 1.100.0 (`0ef1bc386`, LLVM 23.1.5),
  cargo 1.100.0. `results/environment.json` preserves exact versions and digest.
- Guest reports Xeon Platinum 8573C and CPUs 0–8. Sysfs CPU topology and cgroup
  controls are unavailable; physical exclusivity cannot be established. Formal
  performance experiments are blocked. Exact correctness/probe counts may run.
- Public evidence audits saved in sources/millennium.md and other-mathematics.md.
  These cover all seven Millennium problems and selected important 2026 results,
  actual paper/Lean source, and independent assessments. Large proof projects
  were not locally rebuilt. Scope gaps are explicit; no exhaustive literature
  completeness is claimed.
- Selected first falsifiable bridge: exact low-order deadline moments as a
  sufficient negative-expiration certificate. Known inequalities are credited;
  no originality or full-engine performance claim. Derive integer bounds and
  equal-summary adversaries before constructing a prototype.
- Next: finish data-structure source audit; prove/check moment boundaries; run
  baseline tests on exactly Rust 1.100.0. No production source changes.
