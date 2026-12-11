# Session F second distributed correctness round

The immutable original GitHub Actions artifact from run 48764510112/job149912655443 is retained byte for byte as original-run.zip. SHA256: fc8e3724e42a82822d1b87d3d901c9e6a20d3168acd0b0f6cead815d74e8390f. It includes exact source patches, compiler/Cargo artifacts/source maps, per-test logs, source and binary hashes, and the full candidate library log. The initial common-fixture type error and symmetric correction remain in research branch 52ea182e20f56c5331f0e74312735bd9cf291bd7.

Both roles use the same four test-file bytes. The common parent produced 11 passing controls and 12 specifically expected failures; the candidate passed all 23, then all 164 default library tests. There was no external timeout or arbitrary crash accepted as a counterexample. The two deadlock oracles require an explicit history-owned/active-unavailable schedule and their own child deadline. Test durations are not performance measurements. Four test groups ran independently against the same composed pair of ELFs; this is not a claim that every intermediate publication commit was separately compiled.

## Direct SAVECONFIG

Direct SAVECONFIG rewrites an unchanged, already published routing image. A failed preparation or rename now returns an error while leaving routing available and allowing a retry. Shared topology mutation failures still fence, and SAVECONFIG cannot clear an existing fence. EXEC retains its separate prepare/native-commit/publish boundary; storage rejection rolls back, while postcommit publication failure keeps the existing conservative fence, including a SAVE-only transaction. Eight real Session/RESP2/RESP3/native Search/filesystem oracles: parent six pass/two expected assertion failures; candidate eight pass.

## Election-specific promotion authorization

The decision to promote now carries its exact election epoch. Under the state lock, promotion verifies that the same election is still installed, its epoch is not older than the current global epoch, and its votes still constitute the current eligible slot-owning primary quorum. TAKEOVER is a distinct explicit permission with an exact epoch. A progress decision can no longer consume a replacement FORCE election or votes invalidated by role/slot/membership changes. Nine real state/persistence/native-data tests: parent three passing controls/six prescribed failures; candidate nine pass. This is not a proof of joint-consensus membership changes or arbitrary network partitions.

## FAILOVER history / attempt lock order

The handoff captures the current native replication cursor before acquiring the active-attempt lock. It then revalidates attempt identity under that lock before changing phase or role. This removes the active-to-history order that conflicted with actual direct/EXEC ABORT already holding history. Two scheduled parent deadlocks reach real history ownership and active unavailability before their internal safety deadline; candidate direct/EXEC both complete. Replacement-generation and fresh native cursor controls also pass. This does not prove remote PSYNC completion or arbitrary host-writer cutover semantics.

## Sentinel monitor-owned peer sessions

The runtime peer registry is now grouped by monitored name before endpoint address. Independent monitor identities no longer steal each other's probe timestamps, authenticated transports, rename context, or health/INFO observations at one address. Connections continue to be reused within each monitor; removal drops that monitor's owned links while other monitors remain live. Two actual production-monitor-loop tests use a loopback RESP peer, real MONITOR/SET/REMOVE commands, repeated probes, authentication/rename changes and observed EOF. Both old-role tests fail the prescribed observation assertions; both candidate tests pass. REMOVE/re-add entirely between monitor snapshots remains an unproven ABA boundary; this change does not claim to solve it.
