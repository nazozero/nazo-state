# Bootstrap CI measurement R2: explicit connection budget

This is a new measurement helper, not a product change, rebuilt binary, repaired R1 result, or replacement for the lost local experiments. Do not append the first six successful R1 cells to the new panel.

## Retained failure and corrected contract

CI run 48818552497 ended with runner exit 1 on its seventh planned cell: candidate `c0`, ordinary `tcp4/Memory/kv/read`. The four logical CPUs were split into service `[0,1]` and client `[3]`. The original immutable launcher passed `len(service_cpus)=2` as the CLI positional `CONNECTION_LIMIT`; this is not the number of workers. Clients 0 and 1 completed SET+GET setup and held their sockets at `prepare_ready`; clients 2 and 3 reported ECONNRESET. The original server stderr is empty, and its exit code/stdout were not retained. A capacity of two is concretely insufficient for four clients; the old evidence cannot independently exclude another contemporaneous service failure.

The independent offline review, original 81-file identity inventory, source excerpts and histogram/count checks for the six successful prefix cells are in `../bootstrap-ci-measure-r1-first-actual-independent-review/`. They remain partial evidence and provide no completed performance acceptance.

## Minimal change

- Keep all product/driver ELF identities, two exact artifact runs, roles `p0/c0/p1`, full feature union and old 14-file R3 build contract.
- Keep the original Rust driver, workloads, 16 cases, 3 blocks, 500 ms target, 60 s maximum, minimum 1000 batches/client, seed 158, four clients for TCP4 and the existing CPU policy.
- Copy the R3 Python runner into this separately identified directory. Its `common`, scripts, VERSION and artifact checks still come from the untouched sibling `pr158_service_build_r3` directory. `source_hashes` continues to identify that original build helper; the new `measurement_adapter` field identifies this runner and launcher explicitly.
- Replace only the two server-launch calls with `service_launch.server`. Pass a separately named connection budget `max(measured_clients + 1, len(service_cpus))`. The extra slot covers the original connect/close readiness probe until server-side EOF retirement. On the observed CI topology, TCP4 uses 5 slots and TCP1 uses 2. Every role uses the same rule. CPU affinity remains independent and unchanged. The connection budget can affect admission queue capacity; this explicit new contract is not called byte-equivalent to the invalid R1 setup.
- Record server argv, requested/observed affinity, startup stdout, readiness kind, error, status before harness cleanup, whether SIGKILL was requested, and waited exit code. Record each driver status before/after cleanup. Server/driver diagnostics are written before the first product timing barrier or after the measured phase, not inside the driver timing loop. Service-startup wall time includes these launcher bookkeeping operations and should not be compared to an older launcher as pure product startup time.
- Preserve the existing server shutdown policy: harness SIGKILL followed by wait. This Memory panel does not add a persistence/power-loss claim. An unexpected server exit before planned cleanup is rejected. New post-panel checks require successful driver exits and complete server launch/exit records for every TCP cell.

## Ownership and preservation

The launcher does not create a new session or process group. Its server and all drivers remain in the outer runner's owned group. It only signals its own unreaped child; after reap it records status. The unchanged outer supervisor proves its group is absent before traversing/copying raw outputs. Timeout/interruption still preserves partial rows, driver logs, protocol, available histograms, per-phase resource snapshots and failed storage; unknown cleanup remains receipt-only. No old log or manifest is edited.

## Publication and execution (root only)

Publish this directory as `tools/research/pr158_bootstrap_ci_measure_r2` next to the unchanged `tools/research/pr158_service_build_r3`, on a new research branch `research/pr158-bootstrap-measure-reset2-r2`. Install the included workflow under `.github/workflows/`. Download the exact original artifacts using the unchanged workflow steps. The wrapper validates all archive/source/build identities before starting a fresh full 144-cell panel. No local workload, helper or product was run while preparing this source.

The new result still requires independent raw analysis, all adverse outcomes, same-ELF A/A comparison, and explicit CI topology/isolation limits. P99 remains pooled batch latency; three blocks and 1000 samples are not a confidence proof. This is a focused Bootstrap experiment, not global PR158 performance closure.
