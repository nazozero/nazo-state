# Sparse dynamic retrieval research — Issue #27

Independent branch: `research/27-sparse-retrieval`.
Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Date: 2026-11-29 (Asia/Shanghai).

The parent's minimum-cut theorem is an exact **evaluation tool**, not this
task's proposed new data structure. This directory studies the relationship
between redundancy, sparse updates, restricted raw access, shared query
support and changing availability. All raw symbols remain independent.

## Scope and isolation

- Only this directory and Issue #27 are writable research targets.
- Do not inspect or take over live Issues #19/#22/#23/#24, their branches,
  workspaces or searches. The parent references #19 only at fixed
  `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`; its H=5 search is not run here.
- Exact Rust **1.100.0**, Edition **2024**. Independent Python finite oracles
  use the standard library. Parent proof/code files remain unchanged.
- Mathematical discovery, construction, prototype, mature algorithm and
  complete engine are separate gates. No engine speed claim follows from a
  scalar retrieval construction. No automatic merge to main.
- The target raw cell is inaccessible by model assumption. Ordinary direct
  array access is the one-probe control when it is permitted.
- Charge encoder construction, field width, value-dependent state, support
  discovery/storage, update reads and writes, availability maintenance and
  retained transcripts separately. Fixed index routing does not solve exact
  arbitrary-key lookup or Rust native-value ownership.
- Credit graph codes, projective geometry, erasure decoding and graph cuts.
  A new scoped theorem in this project is not a worldwide priority claim.

## Evidence and recovery

Start with [RESUME.md](RESUME.md), [HYPOTHESES.md](HYPOTHESES.md) and
[verification/BASELINE.md](verification/BASELINE.md).

The initial independent acceptance checker compares full q enumeration,
full-domain adaptive decision-tree optimization and the frozen Rust cut
implementation. Its 660 cases and scope-negative controls agree.

Root alone commits/pushes and updates the Issue after each effective stage.
Subtasks have disjoint `graph/`, `algebra/` and `verification/` directories.
Only compact reproducible receipts and representative certificates belong in
Git; binaries, scratch batches and timing outputs remain outside the tree.
