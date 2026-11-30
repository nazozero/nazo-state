# Public checkpoint I/O-gate correctness checks

This Linux-only helper exercises the **public** `DurableStore` implementation
and actual journal files. It complements deterministic source-module lock probes
in `tests/u9_blocking_causes.rs` and the committer's private invariant tests.
It reports correctness/progress observations, not performance results.

## Mechanism

`gate.c` interposes only the first selected checkpoint boundary in its process:

- `before-sync`: immediately before `fsync` of `checkpoint.tmp`;
- `after-sync`: after that real `fsync` succeeds and before rename;
- `after-rename`: after the real checkpoint rename succeeds and before the
  subsequent directory synchronization.

Descriptors are identified via `/proc/self/fd`; ordinary WAL/initialization
syncs are untouched. The shim reports its boundary on an inherited pipe and
blocks on a second pipe. `R` continues and `E` injects `EIO`. There is no spin
loop or periodic gate polling. It does not replace journal encoding, writes,
rename or recovery with mock implementations. Syscall interposition is strictly
a correctness instrument and must never be used for timing comparisons.

The Rust session stores complete, distinguishable 64-byte payloads with explicit
key/version. It acknowledges a two-key transaction to version 1 before the first
checkpoint. After the I/O boundary is held, the controller asks for an unrelated
read, a two-key transaction to version 2, and a second checkpoint. A custom
serializer reports which versions each checkpoint actually encodes; it does not
change any stored payload. Original values are non-Clone.

## Checks and bounds

The fixed controller plan has ten cases: baseline and candidate each execute a
successful gated checkpoint, an EIO gate, and three SIGKILL cuts.

Candidate success requires the actual unrelated read to **finish while the I/O
gate remains closed**. The version-2 writer must reach its callback while the
gate is held, without an acknowledged completion. CP2 starts after that staged
writer; after release it must encode version 2, both checkpoints and the writer
must succeed, and reopening must recover `[2, 2, 0]` with valid payloads.

The baseline negative control observes no read completion until the gate is
released. Its finite observation alone is not proof of a particular blocked
instruction: the deterministic `try_read` probes and audited source establish
all-shard exclusion. Candidate positive completion is the direct public progress
witness. The same qualification applies to absence of an early ACK; private
committer tests establish the queue invariant, while this helper checks the
observed application acknowledgement order and actual recovery.

EIO requires both checkpoints and the queued writer to return errors, a later
read to fail closed, and reopening to recover the already acknowledged version
1 pair. A reader that completed before failure may correctly have succeeded.

SIGKILL occurs only after the shim reports the selected real I/O boundary.
Reopening must preserve the acknowledged lower bound `[1, 1, 0]`, equal pair
versions and exact payload contents. These are **process crash tests**. They do
not simulate a machine losing volatile device/cache state or certify physical
power-loss behavior. A post-rename process crash cannot certify the omitted
directory sync on a physical power failure.

Every case has a fresh owned directory. Successful cases remove their small
temporary state; failed cases preserve it. Every result and full event log is
flushed to `cases.jsonl`; no retry or replacement is automatic. A controller
failure kills only its owned child. Its input binary/shim hashes and fixed plan
are in `manifest.json`.

## Build and execution

The integration owner must build two copies of this same harness, one against
F8 baseline and one against the candidate. Use separate Cargo targets and retain
source/ELF identities. The Cargo dependency path `../../..` resolves to that
copy's repository root. The harness has its own workspace and lockfile.

```bash
cargo build --release --manifest-path research/tail-stability-round9/io-gate/Cargo.toml
cc -std=c11 -O2 -fPIC -shared -Wall -Wextra -Werror \
  research/tail-stability-round9/io-gate/gate.c -ldl -pthread -o /path/to/u9-io-gate.so
python3 research/tail-stability-round9/io-gate/run.py \
  --baseline /path/to/baseline/nazo-u9-io-gate \
  --candidate /path/to/candidate/nazo-u9-io-gate \
  --shim /path/to/u9-io-gate.so \
  --output /path/to/new-result-directory \
  --work-root /workspace/scratch/u9-io-test-data
```

Build and run under the project's shared timing coordination. The output
directory must not already exist, preventing accidental overwrite of a prior
attempt. Actual results belong in the separately recorded execution receipt.

## Executed source and controller-only follow-up

`../results/io-gate-attempt-01/` records a complete **10/10 passing** first
execution, including both independent helper builds, the shim build and all
events. `executed-helper-source.tar.gz` contains the exact helper inputs used in
that execution, checked against the build manifest before any later edits.
`independent-review.json` separately rechecks its full maps and event ordering.

The current v2 controller subsequently strengthens the baseline CP2 assertion
to require all three encoded keys and adds cooperative SIGINT/SIGTERM handling.
Signals set a request flag; bounded waits then unwind into owned-child kill/reap
and retain a cancelled case. This avoids throwing from inside child creation or
cleanup. A running recovery subprocess is still bounded by its existing timeout.
These controller-only repairs do not change either executed Rust binary, C shim
or first-attempt result. The stronger map check was independently applied to the
retained events without rerunning cases. Do not relabel the archived v1 execution
as an execution of v2.
