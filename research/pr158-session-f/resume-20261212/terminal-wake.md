# F terminal wake leaf

- Frozen product baseline: `e26a002ed7924a652546b7f32c619375ade291e0`.
- This common oracle calls only the existing `Follower::revoke_receiver`; no new terminal helper is stubbed into the parent.
- Four exact tests live under `replication::follower::terminal_wake_tests`: poisoned notification, poisoned empty slots, an already inserted slot without a byte, and a closed wake reader.
- The fixtures retain a live Session and independent TCP clones through assertions. They record real peer EOF, real nonblocking wake bytes, slots, role/cursor fields and unchanged poison bits before cleanup.
- The old wake can panic before socket shutdown. Recovering the locks but keeping the old empty-set-only write also fails the already-inserted-slot case.
- Common test helpers expose only test locks and the existing native wake_pair with both endpoints nonblocking; normal wake methods are unchanged.
- Expected parent failure is a hypothesis until the root execution gate runs. No compiler, service or platform experiment was run while preparing this leaf.
- This leaf does not join receivers or complete the shared service lifecycle; receiver ownership remains a separate HOLD study.

## Candidate

- Common oracle commit: `0c2da28`; its four test functions and test-lock helpers are byte-identical in the candidate.
- Record::wake_terminal upgrades only the existing Weak wake binding while recovering the notification guard, then releases that guard before invoking Wake.
- Wake::ready_terminal recovers the slots guard, inserts the slot, releases the guard and always attempts the existing nonblocking writer, preserving the normal EINTR retry and ignored terminal writer errors.
- Follower revocation publishes client.closed, shuts down the cached transport and only then calls terminal wake. No notification error can short-circuit transport shutdown.
- Candidate-only `session::terminal_wake_tests::ready_terminal_preserves_poison_with_a_shutdown_writer` explicitly shuts down the writer, observes a real non-WouldBlock write error, then verifies slot insertion and retained poison. Closing a TCP reader alone does not guarantee the next write fails.
- Both new helpers are currently gated by replication, their sole production caller; A can broaden that gate together with an actual generic owner call. Ordinary wake/ready and business poison behavior remain unchanged.
- The source manifest was updated only for changed/new files; no historical evidence was regenerated. Static diff/format checks are not runtime acceptance.
