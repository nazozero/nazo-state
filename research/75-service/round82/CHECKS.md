# Round82 checks

Author-run new checks only; no independent production acceptance claim.

- Final quiet held-real-sync control at B: four processes, inline/quiet x success/reported EIO. Cold reads before release: inline0/32 in both, quiet31/32 and32/32. Every held cold key has an actual failed-lock trace. No early same-key reply/ACK; recovery/suffix assertions pass.
- Final quiet six boundary panels at A: ordered replies and SIGKILL recovery, successful-sync-then-reported-EIO poison/suffix, kill during held sync, disconnect during held sync, exact TTL/GT/multi-EXISTS, native oversize no change to value/deadline/WAL. All pass.
- New completion stress: lane/quiet x normal/EINTR, each65,536 lane commands +16,384 cold GETs. All327,680 replies checked. Each faulted process observes1,008 injected EINTR; no completion loss, hang or mismatch.
- Normal service panel:30 processes,3,600,000 GET offered,3,598,514 completed and1,486 explicitly refused by the client FIFO admission cap;17,280 original ordered Sync INCR. All received replies/final values correct. Two incomplete-work rows retained and excluded only from their matched-work pairs.
- Count panel:18 processes, each25,024 GET +200 Sync INCR, zero refused, exactly200 real fdatasync. No instrumentation in normal performance processes.
- Component panel:24 processes,200,000 roundtrips each, actual Connection and8-byte token.
- Rust1.100.0 service tests with cost-study,io-isolation:2 passed. All-features/all-targets check and default service check passed. Targeted rustfmt check passed.
- No change to core src/, Cargo.lock, original command interpreter, WAL encoding, sync, publication, recovery or ordinary-memory path. No tests from the old full matrix are counted as newly run.
- Small receipt/source/evidence verification is executable in verify82.py; all tables regenerate from retained rows.

Before final recording, original-format Windows files were normalized by rustfmt on A for the three changed Rust files; exact canonical compiler-input hashes are in both receipts. The A receipt also records an unrelated formatted, unbuilt journal80.rs; that exception is explicit and checked. No ELF or large trace is committed.
