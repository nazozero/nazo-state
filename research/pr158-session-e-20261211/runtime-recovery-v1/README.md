# Session E runtime replacement recovery

At approximately2026-12-11 15:07UTC the execution server changed. A successful command in `/` showed that the old scratch root and audit directories were absent. This was a runtime/workspace replacement, not an experiment result or approval rejection. All published product commits and completed evidence remained on their E branches, and the final isolated Actions study continued unchanged.

## Verified restoration

The E evidence worktree was restored from `f1fbfb281b92d33c0873f2d078675fd4ff50f5a8`, full tree `a0f951d3074155d5ac95e3cc10796e7a08b7290b`, with a clean index. The independent auditor then resumed from the published original scripts. It downloaded only the newly completed in-place single-node artifact; no completed experiment was rerun.

The old tracked dirty work was reconstructed from its actual published products: JSON `7f65b24e`, Search `1395340a`, Vector `6b5c298a`, on original base `3207c15d`. The whole reconstructed patch is **14,245 bytes**, SHA256 **19e1b2bfbee6461e520146af67193b26e983ec5448f6bb3b2b0f0c4bbb3b6d08**. This exactly matches the saved patch and its last pre-replacement check. Two selection-test files were restored from their original commits; the detailed per-file identities are recorded in the JSON proof.

The fresh shallow Git repository initially printed7-character object abbreviations, while the older larger repository used8. Its first patch was6 bytes shorter across three index lines. Explicit `git diff --binary --abbrev=8` reproduced the complete original patch byte for byte. No product source adjustment was needed. This formatting diagnostic is retained, not treated as a changed source or failed correctness test.

The restored dirty draft lives at `/workspace/scratch/ac50cc343342/nazo-state-e-inherited-recovered`; the evidence branch worktree is `/workspace/scratch/ac50cc343342/nazo-state-e-evidence`. Earlier local-worktree paths in historical notes refer to the replaced environment. Their published branch/commit identities remain authoritative.

## Preservation boundary

The old scratch copies of original Actions ZIP containers and excluded ELF bodies disappeared with the old environment. Their original GitHub artifacts remained available. All previously preserved non-ELF member bytes, raw metrics, source/profile identities, earlier full-stream ELF receipts, portable reviewers and counterexamples were restored from the evidence branch. This is not a claim that absent original ZIP or ELF bodies were recreated from their hashes. Historical checkpoint statements that scratch ZIPs were still present were true at their recorded times and are superseded by this recovery note.

The exact reconstructed patch is now included here so a later recovery does not depend on a transient scratch copy. No Rust build, product process, performance run, destructive branch operation or main/PR mutation was used for this recovery.
