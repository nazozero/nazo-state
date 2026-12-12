# F: local Failover cleanup state controls

Status: source-only candidate, not compiled or executed. The inherited receiver
and Failover registries remain **resource HOLD, not approved for integration**:
completed handles still accumulate until terminal join.

## Provenance and change

- Base: `1a73614e3c3ac84886140fc779fb05b7fd727465`.
- Receiver ownership: `c03e8ed2148d5fcc4240bb0d7134eb9cb3360284`.
- Failover ownership: `16f0c2ea39db056bdefb1d0b7919db1021921213`.
- Six frozen source blobs were read directly from the interrupted composition's
  Git index. Its unstaged hooks and untracked drafts were not read or copied.
  The composed Follower retains the base's Record and terminal-wake fixes.
- `finish_attempt` extracts the existing bind tail without changing the
  active/phase/role checks, resume or logging order. The original bind calls it.
- The test-only transport fixture now returns a real empty thread handle. Its
  existing lifecycle control and all new controls use the receiver owner to join
  that handle; no production transport is initialized by the new controls.

## Exact controls, pending execution

Prefix: `replication::failover::cleanup_tests::`

1. `current_switching_error_clears_target`
2. `current_switching_success_preserves_target`
3. `stale_switching_error_preserves_current_attempt_and_target`
4. `failover_owner_finishes_cleanup_before_follower_fence`

The controls construct `Attempt`, `Memory` and fixed results directly. The
address is an inert state marker. The fourth control runs only the private
cleanup function in a local Execute closure, joins the real Failover owner,
observes the resulting role while Follower is still open, then permanently
fences and joins Follower. Each fixture also joins during unwinding.

This is evidence scope for private cleanup, local state and mechanical owner
composition only. It contains no new socket connection/listener, protocol frame,
production protocol interaction or reversed-order end-to-end reproduction. It
does not establish real bind-loop behavior, network shutdown or Native reopen.

## Static checks and next step

Whitespace-normalized comparison against the frozen Failover source confirms
the extracted tail is unchanged except its borrowed argument; the bind body is
unchanged except the single helper call. The new controls contain no network or
protocol initialization entry points. `git diff --check` passed.

Formatter: `/workspace/scratch/f24e11454917/toolchain/rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin/rustfmt`,
`rustfmt 1.11.0-stable (20ddd01716 2026-11-25)`, edition 2024,
`skip_children=true`. Formatting is not compilation or product validation.

Next: root may compile and run these exact local controls in its isolated
validation environment. No performance or resource-adoption conclusion is made.
