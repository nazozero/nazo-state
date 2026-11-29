# Recovery entry

Start at Issue #29's exact latest SHA, not a moving branch name. Read
`CONTRACT.md`, `JOURNAL.md`, and each subdirectory's plan/proof before running.

Parent is `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Branch is `research/dependency-frontier-20261129`.
Only `research/dependency-frontier/` is writable for this task.

## CP0 — scope and accepted starting controls

The fixed four-event width-two adversary and one-reassignment positive
control are the first acceptance targets. Current parallel hypotheses:

- A fixed explicit recoloring budget cannot maintain exactly two named chains
  for arbitrary-length up-growing width-two input.
- The mutable dependency interface is smaller than total history: connected
  incomparability components may seal permanently, permitting persistent
  chain expressions and stable-handle certificates.
- A sealed historical ideal admits query-relative portal signatures; arbitrary
  future references to its interior are a necessary negative control.

These are hypotheses at CP0, not accepted conclusions. Next: reproduce the
parent's smallest control, independently verify a parameterized adversary,
and write precise symbolic update invariants before prototype implementation.

Exact compiler is available through rustup or a direct Rust 1.100.0 binary;
verify `rustc -Vv` before use. Do not borrow tools from other research workspaces.
Temporary binaries/results go in an external scratch directory. Evidence
source and compact JSON receipts stay here. No hardware speed claim is planned.
