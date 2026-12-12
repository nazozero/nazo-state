# F: Sentinel monitor panic payload ordering

Base: `85a30ce4b1da2fc81a45568b740a4a4c814553c7`. The previously measured worktree
is unchanged. This independent branch first freezes a common oracle and then a
minimal product repair. No compilation, test execution, native witness, GNU probe
or push accompanies these source checkpoints. The existing twelve controls are
not rewritten.

## Common oracle

Exact name:
`sentinel::scripts::lifecycle_tests::monitor_panic_payload_follows_script_reap_and_terminal_publication`

The common-only change adds one test and a test-only read of the terminal flags.
It uses the existing real script-child fixture and a real owner-spawned monitor
thread with a controlled panic payload. Payload Drop records terminal flags,
queue ownership and whether the child listener has closed. It then starts a real
second join caller and waits at most two seconds for that caller to return.

The old owner is allowed to leave Drop, actually reap the child and finish both
callers. Only after checking those completions may the test emit
`F_SENTINEL_PAYLOAD_ORDER_NEGATIVE`: Drop saw `(joining, joined) = (true, false)`,
an owned live script, and a started caller blocked until Drop returned. A generic
readiness or receive timeout is a separate failure and never earns this marker.
The candidate must instead report an empty queue, a closed child listener,
published completion and a sticky monitor error from the caller during Drop.

Run each exact in its own process under root's 90-second hard deadline. Internal
waits bound the payload probe; real native joins and child cleanup still need the
outer process deadline for unexpected deadlocks or process errors. The common
oracle is intended to fail with the marker on its base and pass on the product;
neither outcome is claimed until root executes the frozen pair.

## Product boundary

Common-only checkpoint: `239c7c3faf99f822ae11729aba693b016d9b0d8a`.
The product keeps the common oracle file byte-identical.

The repair retains the single monitor panic payload on the joiner's stack until
the native monitor join and script cleanup have completed and terminal state has
been published without holding its mutex. Payload destructors then run outside
the terminal gate. Sticky error returns from concurrent callers do not promise
completion of arbitrary panic-payload destructor resources. Script-error retries
and the existing monitor/script ownership algorithms remain unchanged.

Sources use rustfmt 1.11.0-stable from the session's existing stable toolchain;
the source manifest is updated incrementally without replacing unrelated entries.
