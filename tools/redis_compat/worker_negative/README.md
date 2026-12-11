# Session D: exact worker regression negative controls

## Delivery status

Source-only preparation. No compilation, test execution, service, benchmark,
commit, push or workflow dispatch occurred while preparing this bundle.

The protocol is anchored to lifecycle commit
`023a278d4298d136e5e213a61ed87f5c45ca3e81`. The inspected worktree was at
`04deb2dc039241fbab285b3f6da61db9f1763511`; its three relevant files are byte-for-byte
identical to the anchor. This control does not follow the latest PR/main head.

The complete test source SHA-256 is:

```text
241a79b34ea1810251cdce0021e0fd4863da3c968bb9a19480a33baba54b2891
```

`protocol.json` records all three source hashes, Git blob identities, protected
hook fragments, negative-file hashes, patch hashes, exact tests and expected
failure locations. The two patches independently passed forward apply-check
against extracted anchor files. `reference/` contains those unmodified files
for review; it is not needed on the CI runner.

## The two independent changes

| Patch | Sole production behavior restored | Expected failed test |
| --- | --- | --- |
| `worker_receiver_unwind.patch` | Delete the early `drop(receiver)`; receiver remains live until unwind | `script::work::tests::panicking_worker_disconnects_before_releasing_its_claim` |
| `reactor_dispatch_propagation.patch` | Replace connection-local dispatch error handling with historical `dispatch(...)?` | `script::work::tests::failed_dispatch_keeps_reactor_connections_alive` |

Neither patch modifies `work_tests.rs`. All four test-hook fragments in
`work.rs` stay unchanged, including panic injection and `before_unwind()`.
The patches are never applied together. This avoids the invalid counterexample
of replacing the worker file with an older file that lacks the injector.

### Worker marker

The injected worker has published its completion, released its claim and
signalled the test, then waits in `resume.recv()`. Without the early receiver
drop, the one-slot queue is empty and still connected. The second dispatch
therefore succeeds, contradicting the existing `.is_err()` assertion.

The runner requires the exact test-thread panic at `work_tests.rs:254`, the
complete second-dispatch assertion after whitespace normalization, libtest's
one-failed-test summary, and exit code 101. The intentional message
`test-only Lua worker panic` is also printed by the successful candidate and
**does not qualify as a negative result**.

When the test assertion unwinds, its resume sender is dropped, unblocking the
worker. The worker then unwinds and drops the still-connected receiver and
queued task. The negative path does not reach the candidate's explicit
successful-path exit/Arc checks, so it is run in its own bounded process.

### Reactor marker

The first test loop branch injects worker startup failure. Propagating the
dispatch error exits the entire reactor and closes the existing ordinary
connection. The subsequent SET fails in the unchanged request helper.

The runner requires the exact named test and one of these panic sites/kinds:

| Test-source line | Failing operation | Accepted ErrorKind |
| --- | --- | --- |
| 310 | `write_all(...).unwrap()` | `BrokenPipe`, `ConnectionReset` |
| 312 | `read_exact(...).unwrap()` | `UnexpectedEof`, `ConnectionReset` |

It also requires the standard Result unwrap message, libtest's exact
one-failed-test summary and exit 101. FIN/RST timing can change the precise
OS error wording, so the protocol does not pretend there is one portable full
error sentence. The presence of the SET caller at line 367 in a backtrace is
recorded separately. `WouldBlock`, `TimedOut` and `Timeout` are rejected.

This negative fails in the first startup-failure branch. The successful
candidate test covers both startup failure and an already disconnected worker.
The candidate's `reactor.join()` has no internal timeout; the external deadline
is therefore required and is never counted as the intended red result.

## Standalone runner

`run_worker_negative.py` expects Python 3.11+, Linux and an installed Rust/Cargo
1.100.0 toolchain. It creates a new private worktree under `RUNNER_TEMP`, using
the input repository's already verified object database, and an isolated Cargo
home/target. It does not make a second clone of a potentially shallow checkout.

Execution order:

1. Build the candidate **once**, using all server features and an explicit O0
   functional test profile. Run the two named tests in separate processes;
   each must report exactly one passed test.
2. Verify baseline source/test/hook hashes. Apply the worker patch only, build
   the unit-test executable, and run the same worker test. Require the precise
   declared failure. Restore in `finally` and verify original source hashes.
3. Repeat with only the reactor patch and its same test. Restore and verify.
4. Succeed only if both candidate tests passed, both precise regressions were
   observed and every source restoration completed.

Cargo `--no-run` and actual libtest execution are separate commands. Compiler
errors, missing artifacts, zero selected tests, unexpected panic sites,
timeouts and signal exits cannot make the control job green. Each actual test
uses `--exact --nocapture --test-threads=1 --color never` and a default 45-second
deadline. The build deadline defaults to 1,800 seconds. O0/debug1/LTO-off/CGU128,
all actual Cargo artifact features/profiles, compiler version and command
environment are recorded; these are correctness observations, not performance.

Every subprocess starts in its own session. Timeout/interruption sends TERM
then KILL to the entire owned process group, even if the cargo leader exits
before a compiler child. SIGTERM to the Python runner becomes an interruption
so normal cleanup and source restoration can run. Restoration inspects the
actual production-file hash: known negative bytes are reversed; already-clean
bytes are checked; unexpected bytes produce an explicit failure rather than a
broad reset. A forced CI host kill cannot be claimed to have completed cleanup.

The output retains commands, raw stdout/stderr, timeout and exit information,
before/after source SHA snapshots, actual diffs, frozen protocol and patches,
Cargo JSON/artifact identity, invoked executable SHA before/after each test,
verdicts and a final evidence inventory. The executable itself stays in the
private target and is rebuilt between variants; each execution's binary hash
is recorded rather than claiming that one ELF is shared across variants.

Example invocation after placing the publishable files together:

```bash
python3 tools/redis_compat/worker_negative/run_worker_negative.py \
  --repository "$GITHUB_WORKSPACE" \
  --candidate 023a278d4298d136e5e213a61ed87f5c45ca3e81 \
  --protocol-dir "$GITHUB_WORKSPACE/tools/redis_compat/worker_negative" \
  --output "$RUNNER_TEMP/lua-worker-negative-evidence"
```

`--candidate` can select another complete SHA only if the three protected
source-file hashes still match the protocol. A changed fixture requires a new
reviewed protocol, not relaxed error matching.

## Minimal independent workflow

`worker-negative.workflow.yml` is a template to install as
`.github/workflows/lua-worker-negative-d.yml`. Publish these four files under
`tools/redis_compat/worker_negative/`:

- `run_worker_negative.py`
- `protocol.json`
- `worker_receiver_unwind.patch`
- `reactor_dispatch_propagation.patch`

The workflow uses one Ubuntu runner with no performance matrix or dependency
on the performance workflow. It triggers on a push only to
`research/pr158-session-d-lua-worker-oracle-20261211`, and also supports manual
dispatch after GitHub recognizes the workflow. It explicitly fetches the
candidate object and uses the worktree-based runner. Always upload the output
directory, including failed or incomplete controls. The template does not
trigger or redispatch the independent Lua performance study.
