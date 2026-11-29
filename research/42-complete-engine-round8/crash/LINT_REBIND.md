# Crash-helper lint correction and evidence identity

The CI strict Clippy gate in run `46288200179`, job `141425549751`, rejected one
`clippy::unused_unit` in the helper's startup `LOADING` match arm. The old branch
body was `{ () }`; the revised branch body is `{}`. Rust's empty block evaluates
to unit, so this removes no action, delay, condition, retry, write, synchronization,
ACK or recovery check. This is a semantic no-op lint correction, not a claim that
the parsed AST or debug-bearing ELF bytes must be identical.

The original helper source and all original receipts remain in commit
`07b1222ac2105819efd50929e14a01e288ea2a23`. `build-01/`,
`receipts/sigkill-01/`, `RESULTS.md` and `RECEIPT_REVIEW.json` retain their original
identities and observations. The actual old ELF is copied to
`/tmp/nazo-round8-crash-pre-lint-07b1222/nazo-crash-r8`; its SHA-256 remains
`1e8eb5381b6e81edf400bb67c4912afd66c4f026882c569e370fe195f4f77c82`.
`LINT_REBIND_RETENTION.json` records that mapping, the original source hash and the
unchanged old receipt hashes.

The final helper has its own successful source/ELF binding. The bounded
qualification completed under the shared timing lock in `build-02-lint/` and
`receipts/sigkill-02-lint/`: pinned Rust 1.100.0, formatting, strict Clippy with
all targets (`-D warnings`), all four recovery-oracle tests, release build and
all twelve SIGKILL cases passed. There were zero failed or unrun cases. The old
twelve cases are not reassigned to the revised source. The separately frozen
complete-engine performance ELF and its compiled inputs were not changed.

| Final artifact | SHA-256 |
| --- | --- |
| Revised helper `src/main.rs` | `6649281d960d47a29e56a73befeb45908c2b8cd59ca9ce0af9cb2c8ab41fa414` |
| Revised release ELF | `4ffb6d5c655bb9457622c9726ae53703416547c5e549fdc897621312460eb822` |

The complete compiled input map remained identical before/after build and after
all cases. `RECEIPT_REVIEW_LINT.json` independently reconstructs 17,487 complete
ACK records, their per-key ledgers, all 384 recovered key positions and all owning
SIGKILL identities/exit statuses. The live helper checked the complete payloads
of 329 recovered values. All cases recovered a valid complete successor beyond
the final observed ACK prefix; such unacknowledged commits are allowed.

The controller also retained three ACKs already buffered at the cut boundary:
Kevy's requested cut 17 produced 18 complete observed ACKs, and its requested
cut 4097 produced 4099. Their recovery obligations use those full final prefixes,
not the smaller requested cut. Their largest recovered sequences were 19 and
4100, respectively. No ACK was discarded to make recovery pass. All other actual
ACK counts equalled their requested cuts, and no stream had a partial trailing
record.

The read-only audit verified the original ELF backup hash and confirmed that the
original `build-01`, `sigkill-01`, result and review files still match commit
`07b1222ac2105819efd50929e14a01e288ea2a23`. Both generations of evidence remain
available. These checks retain the same process-crash scope; they do not establish
power-loss, transaction-crash or full I/O-error equivalence and are not performance
observations.
