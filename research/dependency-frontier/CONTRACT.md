# Issue #29: dependency frontiers, finite recourse, durable identity

Date: 2026-11-29 (Asia/Shanghai).
Task: https://github.com/nazozero/nazo-state/issues/29
Branch: `research/dependency-frontier-20261129`.
Exact parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.

## Scope

Foundational mathematical research, followed by the smallest discriminating
construction and prototype. A finite or initially slow correct construction is
valuable. It is not a complete engine or a performance result. The initial
model is a finite, up-growing poset of stable, never-reused event identities,
width at most two. Old published certificates must keep their exact stated
meaning. Every representation, discovery, reassignment, retention and recovery
cost is charged. Stable identity does not imply constant-time reachability.

Read only the fixed parent and its explicitly frozen antecedents. Do not read
or change other concurrent research branches, workspaces or Issues. In
particular #19 may only be read at
`1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`, and its search is not part of this
task. No production edits and no automatic merge to main.

## Questions and acceptance

1. Can two explicitly named chains be maintained with a fixed per-arrival
   budget of old-event recolorings? Require a parameterized strategy or
   adversary, including all online choices.
2. Can immutable identity and a different representation avoid rewriting
   history? Count expression nodes, actual logical recolorings, lookup work,
   edges examined, stream count, and old-certificate retention separately.
3. Under which sealing/query contract can history be compressed? Require an
   exact decoder, composition proof, forbidden-extension negative control and
   explicit historical-query obligations.
4. Which stable records suffice for recovery before visibility? Exercise
   partial/missing dependencies and every abstract crash transition. Do not
   infer a Rust weak-memory protocol or physical fsync result from this model.

## Execution

New Rust uses exact 1.100.0, Edition 2024, safe standard-library-only code.
The production manifest inherited at the parent is not changed. Independent
finite mathematical oracles may use Python standard library. Do not run full
engine timing matrices. Initial computation budget: at most 60 seconds per
invocation; record incomplete runs without turning timeouts into theorems.

Root alone commits, pushes and updates #29. Subtasks own `math/`,
`certificates/`, `sources/`; root owns the prototype, integration, independent
acceptance and report. Preserve failures and assumptions. Before longer work,
push the frozen hypothesis, code, budget and recovery instructions. Save
compact receipts rather than opaque binaries or large exhaustive traces.

Credit Dilworth, Felsner, dependency logging, persistent structures and dynamic
coloring where used. Repository-new deductions are not worldwide-priority
claims. Distinguish paper proof, finite checks, prototype, mature algorithm
and native engine.
