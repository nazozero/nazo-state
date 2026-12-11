# Session G: exact default-release TS binding hot24

**Execution is disabled.** This directory supplies the runnable implementation
for the measurement contract frozen before any hot data. It has not built or
run either product. `contract.json` is the unchanged original inert measurement
freeze; `authorization.json` is the separate runtime activation record and is
currently false. Activation requires the root session, two distinct reviewers'
receipts over the exact runtime hash set, and the prerequisite review. Manual
workflow dispatch defaults to false and cannot bypass that file.

## Scope and decisions already frozen

The exact source pair is `7b434a55b2d6718453ed5857234efed7c9eda8cb` →
`0a457b40439fd92f8b18e8275fc6d7bb06031ebc`. Both are built from untouched original
tracked source and original manifest, with Rust 1.100.0 and the repository's
default release O3 / thin LTO / CGU1 / debug1 settings. Service default features
and the complete core dependency feature closure are checked from actual Cargo
JSON and actual rustc argv, including the service `default` marker. Rlib LTO can
be deferred by Cargo; each final executable must use the declared thin LTO.

The 24 cells are twelve genuinely idle KV cells (EmbeddedCommands and TCP,
Memory/Write/Sync, GET/SET) and twelve real two-node TS cells: eight frozen Memory
queries plus short MRANGE and large irregular MRANGE in Write and Sync. All
cells have six prospectively balanced AA pairs, followed by six AB pairs only
when that exact cell's AA is complete and stable. All six ratios are retained;
there is no pair deletion, AA compensation, favorable retry, metric pooling or
automatic product acceptance. A zero/missing/nonfinite required metric remains
unknown. An invalid AA skips only its own AB. A hard correctness/process failure
ends the remaining unexecuted scope with a preserved failure prefix.

AA is 1s, AB is 1.5s, each observation needs 1000 samples and has the original
15s maximum window and sample caps. KV SET is a two-command batch, so its P99 is
the latency of that batch. The eight network queries use the frozen 713 driver
and fixture generator, but **do not use the old packed transport assertions**.
This source pair uses EVAL_RO, with ACL/MULTI/EXEC for data queries and one fresh
peer TCP connection per query. Three real untimed captures retain every request,
reply, connection close and full application-byte count. The timed route is
direct and the observer is fully stopped before the client is launched.

An independent baseline standalone process seeds all four series and supplies
the complete public raw-reply oracle. Timestamp/f64 bits are checked by the
frozen fixture; all six keys per series also retain full DUMP and TS.RANGE bytes,
including source and rollup state. Every completed timed network request
compares the whole public response against that baseline oracle. Candidate
responses never become their own oracle. Large-time and irregular Lua DUMP
branches are valid existing protocol behavior, not packed/native RPC evidence.

## Actual process and persistence evidence

Four disjoint logical CPU roles are required: coordinator, peer, client,
controller. Topology and the original allowed mask are recorded; this does not
claim physical-host exclusivity. One nonblocking exclusive flock covers builds
and all observations. Every stage inherits and verifies the same open lock
inode. The controller starts bounded process groups; timeout/error kills the
whole group. Builds and full source/large ELF hashing finish before timing.

EmbeddedCommands has one real process, including driver loop/timer/histogram
cost. TCP samples both service and the immutable baseline wire client. Two-node
TS samples coordinator, peer and the immutable network client individually and
as sums. Before/after samples include raw CPU clock, RSS, PSS, lifetime VmHWM,
PID, timestamps and actual `/proc/PID/exe` inode/stat binding to a prehashed ELF.
Every client is alive at both barriers; no synthetic zero client cost is used.
Service startup/setup snapshots and the ready sample retain absolute CPU costs
before the measured interval. Memory sums use the same phase, with each PID's
sampling timestamps preserved. These sequential snapshots are not a continuous
or simultaneous peak PSS measurement. VmHWM values are never summed as a peak.

For each successful persistent window, the actual store closes. TCP services
receive recorded SIGKILL and reopen the same directories in the same ordinary
mode. KV verifies the exact acknowledged final value without setup. TS verifies
all DUMP/range snapshots and the full selected public query after restoring only
cluster topology. Actual WAL magic, size, SHA256 and stat are retained before and
after reopen. Successful state bodies are explicitly deleted after verification;
failed state bodies remain. This establishes ACK/reopen behavior, not power-loss
durability. The twelve-path new-source WAL derivation in `source-bound-proof.*`
includes the extra untimed KV SET wire controls inside the original conservative
setup allowance and does not fit a bound to observed lengths.

Native is an untimed identity/function control only. Both arms' actual Native
ELFs and the exact two fixed function cases are retained; identical ELF noise
cannot be attributed to the service change. No Native performance panel is run.

## Evidence layout and reproducibility

`study.py` orchestrates exactly two product builds, one untimed control stage,
then 24 declared AA/conditional-AB stages. `build.py` records full original
source/manifest, actual Cargo messages, compiler argv and immutable original
build manifests. Both arms use the same absolute source and target paths, then
record real relocation before the next arm. `bodies/` retains each actual unique
ELF once; `actual-elf-index.json` maps every arm/role/original path to it. The
shared wire and network clients are built once from baseline, then used unchanged
for both arms. Each direct Rust driver command and source digest are retained.

`observe.py` keeps raw command starts/completions, stdout/stderr, histograms,
process samples, wire bytes, final/reopen state and failed partial observations.
Each stage result retains every pair. The top result is a compact stage index
and lists skipped/uncompleted scope; `complete` never means `adopt`. Final
inventory is made only after all workloads have terminated. Source and target
trees plus native-extracted inherited helper files live outside the artifact;
reproduce them using the frozen Git refs. Do not rearchive old Native/TWA/HLL/
TopK CI packages, source checkouts, targets or already preserved results.

The pure preparation command is safe before activation:

```sh
python3 research/pr158-session-g/ts-bind-hot-study-20261211/preflight.py \
  --repo /absolute/clean/repository --output /new/external/preflight.json
```

It performs only synthetic parser/statistical/source checks. It does not build,
run a service, collect performance data or enable the runtime. The original
contract and all substantive source dimensions must still pass actual builds
and independent raw-result review when execution is authorized.

## Prerequisite and remaining scope boundaries

Checked 0a4 ordinary CI run 48835111480, correctness job 150159647084, passed the
nine common and two private tests. This does not replace hot's actual default
build proof. Existing caller-resource run 48833474090 is **7b→8ca**, independently
reviewed with 41,871 checks and original artifact bodies; it is not relabeled as
0a4 or all-thread CPU/PSS evidence. Production is byte-identical across fe/8ca/0a4
and common fixtures across 8ca/0a4. The separate all-thread requested-allocation
facet remains separate from these process-level hot observations.

Cold is also a separate facet. Its retained proposal has 6×167=1002 fresh
coordinators per role/mode/phase and 12,024 total events. Its 50/100/200-minute
budget scenarios are unmeasured assumptions. Budget and execution remain
unapproved. Hot samples cannot supply cold first-use P99 or startup acceptance.
