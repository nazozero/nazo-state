# Session D: prospective public COMMAND catalog state study

Declared 2026-12-11. This is a new experiment protocol, with no execution or
performance result asserted by this commit. The machine-readable declaration is
`tools/redis_compat/warm_catalog_protocol.json`. Production code is unchanged.

## Question and frozen identities

Does compact Lua command metadata retain its throughput/CPU benefit, and what
happens to the controls, after the complete rich COMMAND catalog has already
been materialized? The shared rich catalog is lazy process-global state. Its
conditional allocation benefit cannot be assumed for a process that has used
public introspection. This experiment changes that initialization state before
the measured workloads on both roles.

The production parent is `646642035c36eba606498fa7ecc3f091f1c7af98`; the candidate
is `3275445c947e484031b6cca34f038b63c3541c50`. The tool base is
`bcd3fba3f9ddb2ffa1e3641206637f02e3bab0be`, including the published whole-panel A/A integrity
fix. The two exact production SHAs are checked before any build. No production patch or test is overlaid on either
role; the same common driver source is linked against each role's actual server
library. Both copies of `src/commands/catalog.json` are source-identical, with
SHA256 `1eed09b6b73a31de605a0ec224de23da58a9193259cda446d9bc60b1c90ea24c`.

The original 384-cell metadata study, its A/A failures, and all unfavorable
control results remain evidence for their original initialization protocol.
This study does not repeat that protocol, replace those results, or supply a
passing A/A calibration for them. Legacy evidence is called `as-is`: no explicit
COMMAND preprocessing was requested. That label does not assert that workload
setup or cold execution could never initialize the catalog.

## Public preprocessing in every measured process

The new factor is explicitly `--catalog-state public-command`. In each fresh
Embedded process, or fresh externally owned TCP server plus driver, the driver
uses the same public connection as the workload to issue full `COMMAND` with no
subcommand. It validates the complete RESP2 frame and recursively checks every
row's ten fields, nonzero arity, unique case-normalized name, child-family
relationship, flag/category/tip arrays, and key-specification structure.

The result must contain 461 top-level commands and 693 rows including
subcommands. Sorted lowercase name, NUL, signed decimal arity, LF produces SHA1
`326c3a7eb5eadcc8f8d4844da85fd9f16af088f1`, derived from both exact production
catalog sources. This full inventory check includes GET, FCALL, CONFIG GET and
the full feature command set. A second public request, `COMMAND COUNT`, must
return 461. A partial, compact-only or reduced-capability result fails before
measurement. The driver records the inventory fingerprint, complete reply byte
length and SHA1, typed-row/count checks and preprocessing elapsed time in every
cell. SHA1 is a consistency fingerprint here, not a security claim. The builder
requires one identical complete reply fingerprint across all observed cells/roles: 192
if A/B is allowed, or all 96 A/A cells if its prospective gate stops the study.

The public COMMAND handler enumerates `top()` and recursively emits children
from `catalog()`, whose OnceLock owns the parsed rich catalog. This precondition
therefore exercises native introspection, not the compact metadata API. It does
not initialize the separate `COMMAND DOCS` documentation OnceLock.

Preprocessing finishes before `prepare`, the single cold workload call, the
32-command warmup, and every steady clock/CPU/RSS/PSS observation. Setup still
performs the original SET and FUNCTION LOAD; workload scripts, reply validation,
terminal GET, CPU accounting and full latency histograms are unchanged. Parsed
COMMAND replies and the temporary name inventory drop before `prepare`. The
small proof record remains in the driver. Connection reply buffers, allocator capacity and ordinary public-command
statistics may remain changed on both paths; that is part of this public-command
state factor and is not separately measured or subtracted. COMMAND/COUNT do not
write native keys, modify ACL configuration or load functions; both roles perform
the same public requests on the same connection before the unchanged workload.

## Panel and interpretation

| Dimension | Frozen choice |
|---|---|
| Storage | Native Memory only |
| Paths | EmbeddedCommands command API, TCP RESP2 |
| Workload order | fcall_calls, fcall_acl, fcall_loop, get |
| Panels | Same-parent-ELF A/A, then parent/candidate A/B |
| Blocks | Six pairs per case in each panel, exactly three AB and three BA |
| Per-cell steady loop | At least 1.5 seconds and at least 1,000 complete commands |
| Preparation | Full COMMAND/COUNT, unchanged setup, one cold command, 32 warmups |
| Seed | 15804, unchanged case shuffle and alternation |
| Measured cells | A/A: 96; only when all A/A gates pass, A/B adds 96 (192 total) |

The original fcall_calls performs 32 real changing INCRs per FCALL. The original
fcall_acl executes and verifies 16 GET plus 16 CONFIG GET ACL checks per FCALL.
The Lua arithmetic loop and complete ordinary native GET are unchanged controls.
No result is inferred for Write or Sync in this Memory-only follow-up.

The separate Embedded construction/PING startup panels are omitted for this
factor; they cannot be made preinitialized before construction. The original
per-cell TCP spawn-to-ready diagnostic is retained outside the steady loop and
explicitly precedes catalog priming. It is not a warm catalog startup result or
an extra measured cell. The ordinary builder path still runs its old startup
panels when `--catalog-state` is absent or `as-is`.

A/A is analyzed before any A/B cell. It must pass whole-panel evidence integrity
and every one of the eight case-wise paired-median attribution gates: throughput
and CPU/op 0.95–1.05, P99 0.85–1.15. Any failed case keeps all 96 A/A cells, records
`status=inconclusive` and `warm_catalog_ab_started=false`, and prevents A/B. An
invalid/incomplete A/A evidence panel instead fails the workflow before A/B.
Catalog state participates in analyzer matching, so `public-command` and `as-is`
panels cannot calibrate each other. Invalid/missing/adverse cells and pairs remain
visible; there is no subtraction, exclusion, threshold change or retry. This
stricter stop rule is prospective for this unexecuted state factor only: the
original 384-cell study allowed diagnostic A/B after case-level A/A misses and
its original observations and interpretation remain unchanged.

Every cell retains the 10,000-command P99 reporting floor. Below it, describe
observed P99 only; above it, the count alone still does not establish a stable
tail. Cold is one first workload command after explicit catalog preprocessing,
not a cold process quantile. RSS/PSS remain complete-process observations, with
the driver included for Embedded and reported separately for TCP. Histograms,
the proof record, reply buffers and allocator retention prevent an exact catalog
allocation estimate or a general process-memory saving claim.

## Construction, validation and isolation

The independent `lua-warm-catalog-d.yml` workflow has one Ubuntu 24.04 job, Rust
1.100.0 and Python 3.12. It preserves the original O3, LTO-off, debug0, CGU128,
incremental-off profile; defaults and explicit sentinel/vector/timeseries/
probabilistic features remain enabled. At these production SHAs Lua is mandatory
and JSON is in Cargo defaults. Actual Cargo artifact features, dependency/profile
signatures, Cargo.lock, rustc invocations and frozen server/driver/startup ELF
hashes are retained. Requested feature strings alone are not build evidence.

Both roles use the same absolute source, target and common-driver paths. Builds
and the existing exact TCP/Embedded metadata correctness oracles run serially
before the panels. Each oracle must list and execute exactly one passing test
with the same requested/actual features and release codegen. Existing ELF hash
checks remain after the gates and between panels. The per-runner inherited
resource lock, affinity separation, cgroup/host counters and fresh TCP server
per cell are preserved. Positional `32` is the TCP connection limit, not shard
count; TCP shards remain unobserved, and Embedded shards remain four.

The full-checkout source manifest check is a remote gate. The local shared sparse
checkout preserves absent research entries only when Git marks them skip-worktree
and their index blob equals HEAD; it does not freeze an actually deleted file.
All logs, source copies, raw observations, failures and artifact hashes upload
with `always()`, under a run/attempt-specific name. Executable binaries are omitted
from the upload as in the inherited study; their identities and original evidence
inventory remain. No prior evidence directory is overwritten or removed.
