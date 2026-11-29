# Latest Q checkpoint and measurement-coordination update

This note supplements the original Q7 restoration. Q7
`934fb464bcb800d6c4445d6ec83d191ff4fdcc5e` remains the latest **completed Q7
performance package**; it is no longer the latest published Q source checkpoint.

## Q8 R1 is fixed source, with performance admission pending

The GitHub commit API and [Issue #34 R1 update](https://github.com/nazozero/nazo-state/issues/34#issuecomment-7259211560)
were read independently during this round. Fixed source:
[`77c844da8009131f89fba02628f563c28c0d0503`](https://github.com/nazozero/nazo-state/commit/77c844da8009131f89fba02628f563c28c0d0503),
branch `research/34-capacity-round8`, parent
`ac8f72426d1563c524b933df5c50b9980f461033`. Its recorded Git tree is
`7fe1cf71dd35a8f3a5393e63648b9f5d7a5cbb40`; commit timestamp is
2026-11-29 16:48:43 UTC.

The production change is small and concrete:

- `src/store.rs` adds a sweep `filter_map` which collects only `(K,V)` when
  `needs_drop::<(K,V)>()`. No-Drop instances can avoid the retirement allocation
  and payload moves; Drop-owning keys and values still retire after unlocking.
- `Store::shrink_to_fit` explicitly locks each shard and calls the existing
  table's shrink operation with `entry.hash`. No ordinary-operation field or
  automatic policy is added. Resident records can move; deadlines, expired
  resident membership and the TTL summary remain unchanged.
- `DurableStore::shrink_to_fit` checks journal health and forwards the in-memory
  maintenance call. It changes no WAL record and does not claim atomic shrinking
  across all shards.

The published checkpoint records eight targeted debug/release checks and a
62-test plus two-doctest full suite. Its correctness and source/ELF reports are
not completed performance results. The declared new finite experiment is 342
processes: 190 throughput, 114 latency and 38 independent allocation census.
At the inspected R1 update, final smoke/ELF checks and the shared-lock wait were
still in progress; the performance matrix had not started. The source checkpoint
is therefore recorded for continuing review, **not folded into the already
frozen F8 candidate or credited with a measured full-path win**.

Q8's pre-freeze ELF report retains an adverse code-generation observation:
Owned sweep becomes 379 bytes larger even though the retirement stride shrinks.
It also explicitly requires rebinding if the final ELF differs. This reinforces
the same admission rule used here: removed source-level work or allocation
does not establish the performance of the complete lifecycle. Q7's resident
hash, absent-only insertion, native ownership and rejected full-hash-filter
conclusions remain inherited.

## Issue #51 shared-lock disclosure and native evidence limitation

The [coordination correction](https://github.com/nazozero/nazo-state/issues/34#issuecomment-7259316822)
reports that Issue #51 originally used no common timing lock. Its six complete
prefix observations covered **2026-11-29 16:52:22–16:54:47 UTC**, followed by an
interrupted invocation; prior compilation and short preflight were also unlocked
without a precise interval in that disclosure. The author retained the prefix
and excluded it from that campaign's performance conclusions, then joined the
common lock. This is an explicit limitation, not a reason to remove F8 slow runs.

F8's native raw rows do not record absolute per-child start/end timestamps. The
available native file mtimes observed in this checkout are:

| Artifact | Filesystem modification time, UTC |
|---|---|
| `results/native/build-receipt.json` | 2026-11-29 16:27:46.348253 |
| `results/native/manifest.json` | 2026-11-29 16:27:46.349560 |
| `results/native/interrupted-prefix.jsonl.gz` | 2026-11-29 16:30:55.789445 |
| `results/native/runs.jsonl.gz` | 2026-11-29 16:34:04.263237 |
| `results/native/receipt.json` | 2026-11-29 16:34:04.274179 |

This archival sequence precedes the specifically disclosed 16:52 load window.
Filesystem metadata is corroboration of archival timing, not a reconstructed
per-observation clock log. It cannot exclude the earlier unlocked compilation
or preflight, unknown unrelated load, or physical-host interference. No stronger
isolation claim follows. All 135 completed native rows, the separately retained
ENOSPC truncation, large inline outliers and unfavorable paired ratios remain
unchanged. Their arithmetic verification remains valid; causal attribution and
repeatability retain the shared-guest limitations.
