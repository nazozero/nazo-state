# Session F: continue the unfinished negative API gate

The previous product matrix is preserved as an **actual failed run**:
[48775007041](https://github.com/nazozero/nazo-state/actions/runs/48775007041),
source `b266f875110e982443b9a03512973e52739253b2`, tree
`fdb8ed7628d349d3f605cf721b0860a52cf4f99a`. Its final compiler gate did not accept
the diagnostic. It must not be relabelled as a successful job.

## Inherited execution, independently checked without another build

The complete original 846,754-byte ZIP is retained byte for byte as
`original-matrix-48775007041.zip`; SHA-256 is
`f078f1b6bdae55306eb1ad6a34cbf619228d6a4704294eca1027a6da30a631d8`.

The offline review made **3,309 checks** against the original archive and the
frozen Git source. It confirms 13 completed positive cells, 191 exact Rust test
executions, and 10 actual TCP probes with 1,277 recorded passing observations.
The probe count includes 8 Cluster catalog probes, the two-node Explicit
TimeSeries probe, and the inherited stalled-shard/deadline probe. Each Rust
test is linked to its original nonzero `--list`, exact command, one-passed
summary, Cargo artifact identity and full feature array. The original commands,
stderr, error and all partial results remain unmodified.

The archive contains the original executable hash receipts, not the executable
bytes. This review verifies agreement among those receipts and raw Cargo
records; it does not claim a new independent ELF hash or another product run.

Recompute from a checkout containing the frozen source commit:

```bash
PYTHONDONTWRITEBYTECODE=1 python3 tools/research/pr158_session_f_capabilities/review_negative_continuation.py \
  --repo . \
  --evidence research/pr158-session-f/20261211/capabilities/negative-continuation \
  --output /tmp/f-capability-negative-review.json
```

The ordinary b266 CI
[48775007029](https://github.com/nazozero/nazo-state/actions/runs/48775007029)
has successful correctness and default ThinLTO release-correctness jobs. Its
optimized-correctness and native-service jobs are skipped. These existing CI
results belong to b266 and are separate from the failed capability matrix.

## Minimal harness correction

The absent-API command used `--message-format=json-render-diagnostics`. Cargo
rendered the expected `E0599` at `src/lib.rs:6` to stderr; stdout still recorded
`build-finished: false`, but contained no `compiler-message`. The original
strict parser therefore reported `expected one compiler error, got 0`.

The isolated correction uses `--message-format=json` for this one command.
The `negative_gate` function is byte-for-byte unchanged. It still requires exit
101, exactly one compiler error, the fixture package ID, `E0599`, the exact
setter name and primary source span, and a failed build-finished record. An
unrelated dependency error or arbitrary build failure cannot pass.

`diagnostic-transport/` and `verify_diagnostic_modes.py` retain the earlier
dependency-free Cargo transport experiment. The same unchanged predicate
rejects the rendered mode and accepts structured JSON. That fixture has no
Nazo-State dependency: it proves the diagnostic transport correction, **not**
the missing product negative-API gate. The original local timestamps, commands
and warning are retained. No compiler was launched for this continuation's
offline review.

## Remaining execution

`tools/research/pr158_session_f_capabilities/matrix-api-negative.json` copies
the two original cell declarations without changes:

1. `feature-union-positive`: compile the shared independent fixture, verify the
   actual core-on/service-off artifact feature union, and execute its two exact
   native-policy/local-persistence controls.
2. `core-api-absent`: compile the same fixture with defaults disabled and accept
   only the original strict absent-setter error.

Re-executing the prerequisite positive fixture is necessary to establish the
negative gate on the new clean committed runner. The other completed product
cells are not repeated. Use the existing serial harness and isolated target,
adding only this argument to the workflow command:

```text
--matrix tools/research/pr158_session_f_capabilities/matrix-api-negative.json
```

The 27 existing static harness controls pass, and the new two-cell preflight is
plan-only. The remote product negative-API gate remains pending until actual
execution completes. No source-level performance change is included here.

## Combination boundary

This F-only source tree does not expose service Search, JSON or Lua capability
selectors. Its two Search/JSON cells remain explicitly not applicable. The
existing local Lua/publication controls are actual coverage of this tree; they
cannot be copied unchanged into A/D/E's Lua-off combinations or counted after
zero-test filtering. The combined graph still requires the service Search
sweep gate, `all(search, cluster)` distributed binding, unchanged local
Plan/Batch/EXEC/reopen controls, and TimeSeries Explicit transport independent
of Cluster.
