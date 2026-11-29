# Q8 recovery checkpoint — implementation and verification

Working branch: `research/34-capacity-round8`, parent F7
`ac8f72426d1563c524b933df5c50b9980f461033`. Q7/P7 inputs and rejected historical
directions are fixed in README.md. Main and other researchers' branches are
not modified. This file will be updated after the finite new campaign ends.

Implemented candidate: one sweep `filter_map`, an explicit per-shard
`Store::shrink_to_fit`, and the healthy-checked DurableStore forwarding method.
No default-path field, policy, hash change, data-structure replacement, queue,
or lifecycle mechanism is introduced. The byte benchmark's Box slices are an
equal caller-side choice for F7 and Q8, not production code changes.

Completed verification: new sweep semantics 3 debug/release tests; new
capacity/persistence semantics 5 debug/release tests; full all-feature suite
62 tests plus 2 doctests (3 subprocess entrypoints are intentionally ignored);
strict Clippy. Full-state smoke on the earlier pre-freeze harness passed its
operations, but its receipt write failed due to transient shared disk pressure;
that attempt supplies no accepted timing evidence. Final frozen-binary smoke
receipts must be written after successful final builds.

Before formal measurement, finalize the non-author harness review, commit all
measurement inputs, run `build.py`, bind both ELF files, run final semantic
smokes, and verify ELF mechanisms. The existing common hardware-work lock may
be held by another active researcher. Wait for it; never create a separate lock
or infer host isolation from acquiring it. No completed old campaign is replayed.

`run.py` never resumes or overwrites a campaign. It preserves every attempted
stdout/stderr, failures and exact latency histograms. Use a new campaign name
only for genuinely new source or hypotheses, never to select a better run.
`PLAN.json` is the finite new capacity/retirement campaign, not a prior result.

Publication note: the initial git push was stopped by automatic review because
ownership had not been verified. Read-only GitHub metadata then established
organization owner `nazozero`, exact clone URL, and current user's admin/push
permission. The same push was subsequently allowed but failed because the
local Git client has no credentials. Use the authenticated GitHub connector
for this already-verified repository; retain exact tree/source mappings if its
commit metadata differs. No unrelated destination is authorized.
