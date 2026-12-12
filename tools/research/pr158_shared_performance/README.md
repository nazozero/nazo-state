# PR158: two independent shared-mechanism screens

This is a small execution adapter around the unchanged default-profile framework
at `d8df4941aa7664b40768b5d2bd1c87f6d8d58676`. Its ten required helper files are
read directly from native Git objects into the runner's temporary directory.
Counters, request generation, response/final-state checks, WAL limits, crash
recovery, A/A gates, A/B summaries and schedules are not replaced or edited.

`pairs.json` freezes the public commits for independent tracking and tick leaves.
Each common parent is directly above `e08ec3a4`; each product is directly above its
common parent. The source gate checks that only its designated product file and
the source manifest change, and that the shared oracle source is identical.

The workflow runs once on push to `research/pr158-a-shared-measure-20261212` or on
dispatch. It first runs one serial **O0/debug0** correctness job: tracking common
parent 13 passes plus the one designated negative control, tracking product 14
passes, tick 2 passes per arm, and both candidates' existing 2-test client-tracking
integration target. Actual test executable identities, Cargo features/profiles,
original logs, and clean source identities before and after execution are kept.
This is not default-release correctness. Its successful receipt/config hashes
gate all four performance jobs without downloading the same evidence repeatedly.

The four jobs are two leaves × the original complete Memory and API panels:

| Panel | Cells | AA windows | Maximum AB windows |
|---|---:|---:|---:|
| Memory: Native, TCP1, TCP4 | 22 | 176 | 176 |
| API: Commands/request × Memory/Write/Sync | 6 | 48 | 48 |

The extra original list/shared-read controls remain, avoiding a new measurement
protocol. The Native/TCP Write/Sync/large panels are not part of this initial
screen. The original 48-case Sync ACK/SIGKILL/reopen oracle still runs against
both exact default-release service binaries in every performance job.

Both arms retain checked-in O3/ThinLTO/debug1/CGU1, default capabilities and Rust
1.100.0. Each job builds service lib+bin together and links its Native driver to
that build's core rlib; API jobs also link the Commands driver to that build's
service rlib. The wire client is identical across arms. The old successful
ubuntu-24.04, two-build-job, four-hour-budget configuration is unchanged. A real
build/resource failure remains a failure; no reduced profile is substituted.

Each job prints a compact numeric table to its log and Actions summary, including
all A/A rejection reasons, adverse throughput pairs and insufficient-tail flags.
One artifact contains the original compact raw observations, histograms, build
identities, failures and summaries. Transient ELF/rlib copies needed to execute
the experiment are **excluded from upload**. `EXPORT.json` explicitly lists this
exception to the upstream capture-time manifests; the artifact cannot independently
rehash binary bodies. No source archive is created. Existing historical studies
are not downloaded or rerun. These screens do not establish combined or final
acceptance, and the adapter never adopts a leaf automatically.
