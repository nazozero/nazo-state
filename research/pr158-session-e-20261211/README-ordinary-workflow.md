# First ordinary-cost workflow publication

This source checkpoint contains the reviewed harness and a fixed workflow,
but its branch is not the benchmark trigger. No Rust build, product operation
or performance result is claimed by publication. The source-only commit uses
[skip ci] because it changes research files only.

The workflow fixes product07a1ad5e3d4621da5670b8f2b277a92c38d5a213. Activation
requires the separate exact-product correctness/release gates and the
scope_fix role of the common full/reduced/full handoff to finish successfully.
After checking those raw results, publish a new activation receipt in a
non-skipped child commit, keeping every driver, plan and metric gate unchanged,
and create research/pr158-session-e-ordinary-benchmark-20261211 at that commit.
That branch creation starts the declared experiment on an independent runner.

This is an automated research correctness prerequisite, not a request for
user approval. Failure evidence remains preserved. There is no automatic
measurement retry or feature/threshold adjustment.

The first workflow has a48-minute job ceiling and45-minute supervisor budget.
It passes actual Rust1.100 paths from rustup which. Artifacts retain every raw
measurement and the nine frozen server/driver ELF files, so reviewers may
independently examine the full/union natural control. Mutable targets, CAS
rlibs and source worktrees are excluded from the routine upload. The ELF
files belong only to the run artifact; they are not committed to source git.
