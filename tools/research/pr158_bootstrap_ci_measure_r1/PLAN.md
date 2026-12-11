# Bootstrap comparison on a fresh CI host

This is a source-only proposal. No helper, executable, service, workload or
compiler has been run for this plan. It does not restore lost local samples.

Publish on the research branch `research/pr158-bootstrap-measure-reset2-r1`,
based on `bf6e5fc93d5319d31448ca280ddca039ebcfb3fd`. Put this directory at
`tools/research/pr158_bootstrap_ci_measure_r1` and the JSON-valid YAML workflow
at `.github/workflows/pr158-bootstrap-ci-measure-r1.yml`. The research workflow
has one Ubuntu 24.04 job, a 90-minute job limit, a 70-minute runner deadline and
bounded signal cleanup. It never compiles a product.

## Inputs and scope

Two exact pre-existing build artifacts are downloaded by run ID and name:

| Role source | Product | Build run | Artifact |
|---|---|---|---|
| head | ff77e624151ad976ce7ef4440fe2a95b3e96c507 | 48792679516 | pr158-o3-ubuntu2404-head-48792679516 |
| bootstrap | ce3f284a4deaa62acdb82c5ff1a81b51150357c2 | 48801968337 | pr158-o3-bootstrap-head-48801968337 |

The helper additionally pins each tar SHA256, byte count, original manifest SHA,
source/tree and build-harness revision. It checks every tar member against the
original inventory, rejects links and escaping paths, and verifies the original
CI completion/quiescence, compiler, full normal features, profile, local producer
freshness, original companion records and executable bytes. Original downloaded
records are not overwritten. Local views change executable/companion paths only;
all such path and derived control-record hash changes are listed explicitly.

The actual builds used Rust 1.100.0 commit
`0ef1bc386059596dada8fb65b50425aab2ea637a`, O3, ThinLTO, debug1, Native CGU1 and
service CGU128. The parent and Bootstrap artifacts were built on different CI
machines; their original platform records are retained. This is a new shared
measurement host, with no claim that an older local or build-host environment is
the same. No Lua optional feature normalization is involved: both artifacts use
the original exact R3 helper with the same full feature contract. The separate
R4 optional-Lua helper is not used by this workflow.

The fourteen R3 source files under `tools/research/pr158_service_build_r3` and
all five original harness files under `tools/redis_compat/pr158_performance` are
hashed against their frozen identities before import or execution. The R3 Rust
driver, Lua scripts, preparation, first-use, warm interval, reply checks, storage
contracts, process sampling and timing functions are unchanged. The wrapper
invokes the original R3 runner as a subprocess; it does not monkey-patch it.

## Fixed experiment

The sixteen cases are the byte-identical `bootstrap-panel-reset2-r1/cases.json`,
SHA256 `6cf49319a6852f8f430c2aebaf0bdad0cf728bdf3658864b7266e9f63985c005`.
They are four surfaces (TCP1, TCP4, EmbeddedCommands, Request) times four case
families: EVAL/read, EVALSHA/SET-return-value, FCALL/read and ordinary GET control.
All use Memory durability, one 16-byte key, 32-byte value and pipeline16.

Roles are ordered `p0`, `c0`, `p1`. The two parent roles are hardlinks to the same
exact parent executable bytes; all three role directories have equal-length
names. Each of three blocks samples the sixteen cases and three roles using the
original Random(158) algorithm. The complete 144-cell order is written before
the runner starts. No selection, trimming, partial-run stitching or retry is
performed. Candidates must be compared with both parent controls, including all
adverse blocks and parent A/A variability. A successful run is not performance
acceptance.

Explicit parameters are `--blocks 3 --ms 500 --max-ms 60000 --min-batches 1000
--timeout 120 --seed 158`. Remaining original bounded request/WAL/batch settings
keep their R3 defaults. Each client must reach the actual time and minimum batch
conditions. P99 remains a nearest-rank pooled **batch** latency. A single cold
sample per new runtime is not a cold P99 or a confidence bound.

At runtime, at least two allowed logical CPUs are required. The first half of
the allowed logical mask is assigned to service/embedded execution; the last
allowed logical CPU is shared by TCP drivers, including all four TCP4 clients.
The coordinator keeps its inherited affinity. Exact masks, allowed affinity,
logical/physical sibling topology, OS, libc, machine and CI run identity are
recorded. Logical mask disjointness does not assert distinct physical cores.
These results must not be pooled with or extrapolated to the old 4+4 local setup.
The job starts no compiler or other product phase while the runner is active;
this is not evidence of exclusive occupancy of the underlying CI host.

## Retention and failures

R3 retains request/configuration, commands, barrier protocol, individual client
results, preparation/first/warm timing, the five process-resource snapshots,
thread observations, every successful warm histogram and every cell result.
Failed temporary storage is copied by R3's existing failure handler. The process
snapshots contain the values returned by the original sample function; they are
not the original `/proc` text files. The wrapper does not claim otherwise.

One owned process group contains the runner and its known subprocesses. Neither
the frozen R3 runner nor original server helper creates nested sessions. Timeout
or interruption first sends SIGINT to a still-unreaped leader's group, then
SIGTERM and SIGKILL with 30/30/5-second waits. After reap, no signal is sent to a
possibly reused numeric PG; only absence is checked. A spawn-assignment gap or
unproved group absence is explicitly incomplete.

After proven quiescence, original completed and partial cell outputs plus logs
are hardlinked into the upload directory and inventoried by path/size/SHA. This
happens for nonzero runner exits too. Any remaining owned Memory scratch storage
is included, so a forced runner exit does not discard its unfinished histogram.
If cleanup cannot be proved, only the
top-level failure/identity receipts are uploaded; live outputs are not hashed or
presented as frozen evidence. `always()` upload preserves these failures. A
cancelled job must not start a new measurement step. Download/preflight failures
also produce an explicit receipt when the checked-out wrapper is available.

The resulting upload contains evidence, not duplicate ELFs or Cargo caches.
Source archives remain independently available under their pinned original run
IDs. Root should independently recompute all cold/warm comparisons, histograms
and five metrics before deciding on adoption. Main is absent from this panel;
there is no main/head conclusion here.

## Later ordinary controls

The importer and role-localized control manifests can be reused by a separate,
explicitly frozen ordinary Native/TCP full-feature inactive panel. Such a panel
must have its own plan, order, complete output and interpretation. This revision
does not add those workloads or expand the sixteen-case scope.
