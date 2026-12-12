# F terminal wake leaf

- Frozen product baseline: `e26a002ed7924a652546b7f32c619375ade291e0`.
- This common oracle calls only the existing `Follower::revoke_receiver`; no new terminal helper is stubbed into the parent.
- Four exact tests live under `replication::follower::terminal_wake_tests`: poisoned notification, poisoned empty slots, an already inserted slot without a byte, and a closed wake reader.
- The fixtures retain a live Session and independent TCP clones through assertions. They record real peer EOF, real nonblocking wake bytes, slots, role/cursor fields and unchanged poison bits before cleanup.
- The old wake can panic before socket shutdown. Recovering the locks but keeping the old empty-set-only write also fails the already-inserted-slot case.
- Common test helpers expose only test locks and the existing native wake_pair with both endpoints nonblocking; normal wake methods are unchanged.
- Expected parent failure is a hypothesis until the root execution gate runs. No compiler, service or platform experiment was run while preparing this leaf.
- This leaf does not join receivers or complete the shared service lifecycle; receiver ownership remains a separate HOLD study.
