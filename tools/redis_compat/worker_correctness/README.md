# Eager Lua worker correctness extraction

This is the minimal correctness extraction requested by session A in PR #158
comment `7618360841`. The production parent is
`3207c15d75d926846fde6d3e368d4de81a4dca3d`. The implementation keeps that parent's
eager worker installation, eager completion queue, reactor `Engine` interface,
and absence of in-flight counters. It does not import the lifecycle performance
candidate or claim to resolve its first-use latency or Write GET counterexample.

The two production commits are independent changes:

1. `be735bfb2f3a570024bfab9dee0b6d188f5a6bfe` closes the panicking worker's
   receiver before releasing its claim and notifying its reactor. The three
   `cfg(test)` hooks preserve a precise pause after release and before unwind.
2. `c82980fd5aedd70f0ea411e90a3107d995ab8645` disposes a rejected task's socket
   and permit before releasing its claim and waking waiting clients. Dispatch
   takes a registry reference for this failure cleanup. The requesting reactor
   returns the peer slot and continues serving unrelated connections. Missing
   and disconnected owners both release their claimed ownership; an installed
   disconnected owner is not restarted.

The prior lifecycle evidence from run `48765324764` remains evidence for its
own `023a278d` production tree. This extraction changes the eager adapter and
test setup, so it requires a new actual run before acceptance.

## Declared gates

`protocol.json` freezes the exact production/test bytes, three injection hooks,
test names, production-only negative patches, and accepted failure locations.

- Candidate: exactly one execution each of
  `panicking_worker_disconnects_before_releasing_its_claim`,
  `failed_dispatch_keeps_reactor_connections_alive`, and
  `failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions`.
- Receiver counterfactual: remove only `drop(receiver)`, retaining the test and
  hooks byte for byte. The exact second dispatch must incorrectly succeed while
  the previous worker is paused, causing the named assertion to fail.
- Reactor counterfactual: restore propagation with `dispatch(...)?`, retaining
  the new rejection cleanup and all test bytes. The ordinary connection's SET
  must encounter an allowed connection-closure error at the request helper.

The missing/disconnected-owner direct test is an additional positive gate; this
protocol declares no extra counterfactual for it. A panic from the worker's
intentional injection alone is not a failed oracle. Compilation errors, zero
matched tests, timeouts, signal exits, and failures at unrelated source lines
are invalid or inconclusive. Every negative source patch is reversed and the
exact original source is verified after its run.

The runner reuses the previously validated worker negative-control harness,
with eager-specific expected assertions and three positive tests. It uses
Rust/Cargo 1.100.0, all declared server features, and the explicit O0 functional
profile with line tables. It records the Cargo artifact's actual feature set
and verifies the libtest executable, hashes, individual test counts, and
source identity. It does not measure performance.

## Invocation in an isolated runner

```bash
python3 tools/redis_compat/worker_correctness/run_worker_negative.py \
  --repository "$GITHUB_WORKSPACE" \
  --candidate "$CANDIDATE_SHA" \
  --output "$RUNNER_TEMP/eager-worker-correctness-evidence"
```

The candidate SHA may be a later research-only commit, provided the three
critical file hashes remain identical to the protocol. The source/output
directories must be new and remain separate. Upload the complete output even
on failure. This source delivery was only formatted and statically reviewed;
no compiler, test process, service, or performance workload was started by the
implementing subtask.
