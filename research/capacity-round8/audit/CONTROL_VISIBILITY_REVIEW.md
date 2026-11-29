# Control visibility and the sealed snapshot

Reviewer: `/root/experiment_review`. This review only read the frozen
controller/runner and source identities. It did not run a benchmark, send a
signal, probe the timing lock, or remove a lock.

## What the tool observation establishes

The second wait call was cancelled and session 13739 subsequently returned
`Unknown process id`. That establishes that the tool session was no longer
addressable through that interface. It does not establish that every OS
process or queued lock waiter has disappeared across PID namespaces. A
process listing from a different namespace would not close that evidence
gap. No global process-absence claim is made here.

Earlier records that describe a controller as "ended" or "stopped" identify
the tool/control discontinuity and the archive boundary. They must not be
read as a host-wide process enumeration. Historical receipts and manifests
remain unchanged; this note qualifies the control-plane interpretation.

## Conditional pre-spawn identity gate

The frozen controller remains SHA-256
`87361552874aec09ccdf3b71557f294fc3af99307b78b62800543efc67670af4`, and the
runner remains
`8aac7a71f950f947bcd42e84619071c3837e9dee43721150d17971618c84d262`.
Their observed sequence is:

1. Acquire the shared `flock`.
2. Call `check()`, which first calls `run.check_identity`.
3. Only after that succeeds, set `attempted = True`, publish the new
   `running` record, and call `execute`/`Popen`.

`check_identity` compares HEAD, all frozen input hashes, the build receipt
and both ELF hashes. The controller rejects an optimized Python invocation
at startup through its explicit `require(__debug__, ...)` check; the recorded
invocation uses ordinary `python3 -B`.

The measured `src/store.rs` input hash is
`9175e0261afa266f3a7d98a0f0a416542666a0960237c026b4532b652a8eb3c8`.
After the independently checked API-only delivery change, the visible file
hash is
`c9f092b85d0b461c64ad04fe679e36eb9b85320e7ff3142499b8d4c5e20a5a68`.
These are unequal. A remaining controller that is still waiting at the
shared lock would therefore fail its source identity check before starting
the next child, provided it sees these same source files, no rollback occurs
before its check, and it continues under the frozen code/invocation. The
exception path leaves `attempted` false, records a preflight/identity stop,
and releases the lock.

This is a conditional refusal mechanism. It is not proof that a residual
process exists or does not exist, is not a forced termination, and does not
cover an execution that had already passed that check under some different
source view. No new collection or recovery copy is being arranged.

## Snapshot and future workspace events

The published package is the sealed 253-observation snapshot whose manifest
SHA-256 is
`38730090c7e428c1aeb50da96625d55e3ccbe0e085e902225ad576fd5b6fb31a`.
Its 506 gzip streams and original metadata bytes were independently
verified. Its partial verification concerns those bytes, not an assumption
that the former working directory can never change again.

If an old waiter later records an identity failure or otherwise writes its
working directory, that is a later control event to preserve separately.
It must not repair, replace or extend the sealed package, and does not
authorize a second recovery. The snapshot still has 253 archived observations,
89 pending records, no original `source_after`, and the original job-182
uncertainty. The unchanged 342-observation acceptance gate still rejects it.
