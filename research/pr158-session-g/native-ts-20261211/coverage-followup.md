# Native TimeSeries coverage follow-up

This is a test-only follow-up to `c7b15a78da72346f3a70eeaec6bd81065baa7faa`.
It changes no production algorithm, wire format, capability feature, timeout,
storage mode or persistence contract. The earlier successful all-feature and
release CI remains evidence for that exact revision; these added tests require
their own CI execution before being called passed.

## Native and legacy test separation

`native_latest_keeps_retired_contributions_that_both_dumps_omit` retains the
two-history information-loss oracle without any EVAL call. The two histories
have identical source/destination DUMP bytes but live SUM values 28 and 37 at
timestamp 9007199254740993. The native ACL oracle is also independent of Lua.

Only these separately named tests require the optional Lua engine at integration:

- `legacy_latest_rejects_unrepresentable_open_compaction_context`
- `legacy_lua_rejects_the_native_shard_envelope_in_script_context`

The second test first executes Lua `redis.call('PING')` and requires PONG. It
then requires the specific rejection from the Lua public-command catalog:
`Unknown Redis command called from script`. This occurs before the native
handler's defensive `script_mode` check. An unavailable EVAL_RO command cannot
satisfy the successful Lua probe. This branch
does not introduce a provisional `lua` feature; session D can gate these two
tests using its real feature declaration. Native fanout, local queries, ACL,
deadline, codec, transport and persistence tests must continue to run with
TimeSeries enabled and Lua disabled.

The first execution at `29053681` had 157 passing server-library tests and one
failing test: the original new assertion incorrectly required the later native
handler's context error. The actual active-Lua catalog rejection is retained
in `ci/29053681-correctness.log.gz` and its receipt. No production change is
needed to expose a private RPC to Lua merely to reach that later guard. The
TCP reopen test and later capability gates had not executed when this library
failure stopped the workspace run.

## Deterministic transport oracles

The tests in `native/transport_tests.rs` use actual loopback TCP connections and
the production coordinator `collect`/RESP decoder. A scripted peer supplies
specific protocol outcomes so that connection and deadline behavior is
deterministic. This establishes transport handling; it does not assert that a
particular historical or feature-disabled ELF emits those outcomes.

| Test | Observable contract |
| --- | --- |
| `native_transport_unknown_and_version_fallback_use_fresh_selected_connections` | Unknown queued command leaves an unread EXECABORT; unsupported version is returned inside EXEC. Both produce a second connection, repeat SELECT 7, obtain ACL GETUSER with the query in MULTI/EXEC, and decode the expected legacy result. The first connection closes. |
| `native_transport_disabled_and_execution_errors_never_retry_legacy` | NAZOTS_DISABLED, CLUSTERDOWN, NOPERM and ordinary execution errors remain terminal both at queue time and inside EXEC. No second connection exists. |
| `native_transport_select_error_cannot_fall_back_to_database_zero` | Failed SELECT ends the operation before a TS query; the coordinator does not silently query DB0 or start a legacy retry. |
| `native_transport_fallback_spends_the_original_absolute_deadline` | The first attempt consumes time. A legacy response arriving after the original one-second deadline is rejected, even though it arrives before a hypothetical renewed one-second budget would end. |
| `native_unknown_protocol_version_replies_explicitly_directly_and_in_exec` | Real EmbeddedCommands execution of version 2 returns the explicit unsupported marker directly and inside EXEC; metadata lookup must not turn it into an unrelated unknown-command error. |

The existing actual-server fanout test now also checks the automatic standalone
local path before setting explicit topology. Its subsequent one-peer/two-peer
and DB0/DB7 checks remain applicable to a TimeSeries-on, cluster-off build.

## Acknowledged persistent Context and real fanout

`native_fanout_preserves_acknowledged_open_context_after_write_and_sync_reopen`
uses actual service subprocesses in both Write and Sync modes. Each mode runs
both information-loss histories. After each mutation reply, it checks the exact
large timestamp and SUM value, terminates the peer, reopens the same native
storage directory, and queries it through the real coordinator in RESP2/RESP3.

The oracle verifies the exact pre-reopen result, identical source/destination
DUMPs, distinct expected SUMs 28/37, an otherwise empty destination, DB7 versus
DB0 isolation, MGET/MRANGE/MREVRANGE LATEST and QUERYINDEX, and absence of EVAL
command stats. This is acknowledged process-reopen coverage. It is not a
power-loss, fsync-fault or historical cross-build recovery proof.

## Remaining integration evidence

Actual new-coordinator to historical-full-peer and new-coordinator to
TimeSeries-disabled-peer executions need separately identified ELFs and saved
wire transcripts. The hosted compatibility harness is separate from these Rust
transport fixtures. The old peer's unrepresentable large LATEST result remains
an explicit failure, not an exact compatibility success.

Session A's request to map six historical failures requires the original six
raw requests, expected replies and actual replies. They were not located in the
available local receipts during this follow-up. The new tests are not relabeled
as those historical six observations, and the mapping remains unverified until
that artifact is recovered.

F's unchanged-SAVECONFIG fix is the separate production dependency
`df68302fe9a6cdb333ef1f3d6e75eec47a0de901`. Its state-transition semantics and
eight save-current tests are credited to F and must be inherited independently
of this G test-only change.
