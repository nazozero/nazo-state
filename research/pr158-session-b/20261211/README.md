# Session B verification inputs

`preflight-and-ci.tar.gz` retains the complete original receipts, all failed Clippy logs, parent-only protocol/fixture checks, and later exact-tree CI receipts. It contains its own SHA256SUMS. See VERIFICATION.md for the original test scope and the deliberate performance-ineligible preflights.

The later `ci-ab91cbf.json` and `ci-67e1bdf.json` inside the archive record complete correctness/release-correctness success after the VisitCase type-only lint correction. Skipped jobs are not counted as passed. No candidate performance result is claimed by this archive.
