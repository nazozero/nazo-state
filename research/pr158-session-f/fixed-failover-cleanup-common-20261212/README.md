# F: fixed Failover pre-stop error cleanup oracle

Base: `d761c5ad9529f9e4d0351a5d01f1831509f69bd3`. This is an uncommitted common
oracle for review. It does not change fixed-owner stop or protocol semantics.
The original thirteen controls are unchanged. No compilation or test execution
accompanies this diff.

Exact name:
`replication::failover::cleanup_tests::switching_error_fixed_before_stop_still_clears_target`

Negative marker: `F_FAILOVER_STOP_SUPPRESSED_ERROR_CLEANUP`.

The original bind cleanup tail is mechanically moved to private `finish_attempt`.
Its active lock scope, current-attempt and phase checks, role configuration,
resume, error logging and Result destruction order are preserved. Production
bind calls the same helper.

The control directly constructs Memory, a SWITCHING Attempt and an already fixed
Err, then calls the actual request_stop and private cleanup. The fixed owner is
published without a worker or pending mailbox entry. A test-only Follower setter
preserves Start's existing `io::Result<()>` signature and returns Ok without
starting anything. There is no bind/initialize, socket, frame or worker execution.

The role/target observation is captured after cleanup but before fixture cleanup.
Only the exact suppressed-error state, after successful explicit fixture cleanup,
earns the negative marker. A timeout, unrelated assertion or destructor failure
is not the intended negative. The current base is expected to produce that
marker; this expectation has not been executed.

A supplies the product fix: a terminal stop must cancel ongoing work without
discarding a SWITCHING error that was determined before cleanup. Preserve normal
ABORT semantics, bounded fixed ownership and the production cleanup order. The
same common test must be used unchanged on that candidate. No old Vec owner is
introduced, and this oracle is not proof of production worker/protocol/receiver
integration or Native reopen.
