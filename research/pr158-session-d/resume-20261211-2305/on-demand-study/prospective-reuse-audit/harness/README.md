# Independent post-run demand-reuse audit harness

This harness is prospective infrastructure for the single original workflow run
`48854468538`, head `2738c1de0b52c206a9b7ccc928464f9f62fbaa47`, branch
`research/pr158-session-d-demand-reuse-20261211`. It does not start, rerun or extend
the experiment. It never imports a producer validator, runs a product ELF or
compiles Rust.

The submitted `source-case.json` deliberately remains `frozen: false`. The
artifact ID, ZIP bytes/SHA256, actual completed workflow conclusion and run
attempt must be filled from the completed source run's actual GitHub API metadata
before root sets `frozen: true`. A run marked successful is not assumed to contain
full AA/AB. The readers determine the actual study outcome from retained evidence.

## Install into the independent audit branch

Root copies these harness files to
`tools/redis_compat/independent_evidence_audit/demand_reuse_harness/`:

- `fetch_demand_reuse_artifact.py`
- `finish_demand_reuse_audit.py`
- `source-case.json`
- `test_fetch_demand_reuse_artifact.py`
- `test_finish_demand_reuse_audit.py`
- this `README.md`, plus the compact frozen local control receipt and logs.

Copy `d-independent-demand-reuse-audit.yml` to
`.github/workflows/d-independent-demand-reuse-audit.yml`. It is scoped to the new
`research/pr158-session-d-demand-reuse-audit-20261211` branch. The workflow also
needs the independently frozen peer readers:

| Scope | Repository location |
| --- | --- |
| Source reader and its test | `tools/redis_compat/independent_evidence_audit/demand_reuse_source.py` and `test_demand_reuse_source.py` |
| Frozen source helpers | `demand_source.py` and `demand_compiled_gate.py` in the same directory; preserve the audited a166/c13 source bytes |
| Metric reader | New `demand_reuse_metrics/` directory containing `audit_demand_metrics.py`, `metrics.py`, `panel.py`, `protocol.json`, `frozen-inputs.json` |
| Metric controls | `test_metrics.py`, `fixtures/first-driver.json`, `fixtures/first-partial-row.jsonl` in that metric directory, and any additional frozen controls handed over by its owner |

Neither peer reader is modified or vendored by this harness preparation. Root
unifies all independently frozen files and the manifest before publication. The
workflow fetches only four exact native Git objects: the new head above, original
compiled driver source `7e98d1d499cf23cafb4a4dce5ac444403b744f27`, common product
`f7ca67585c30881278bb97f2153fb146707bac0a`, and candidate product
`c75287c813c0bd89055128c993192cf76de910c5`.

## Download admission and complete extraction

`fetch_demand_reuse_artifact.py --source-case CASE --check-case` is a local-only
guard. An unfrozen/incomplete/different case fails before creation of a network
opener or access to an API token. The download CLI adds `--output NEW_DIRECTORY`;
that directory must not exist. The workflow checks the source case before the
additional native Git fetch or artifact access.

The downloader retains the exact frozen case bytes and raw workflow/artifact API
JSON. Both API identities must agree with the case, including completed
conclusion, attempt, source SHA, artifact name/ID, archive length and digest. It
makes one ZIP-body request with no retry. The GitHub token is used only on the
fixed GitHub API endpoint. A storage redirect creates a fresh credential-free
HTTPS request. Error reporting omits signed URLs and credentials.

The complete ZIP is streamed to disk and compared against both frozen byte count
and SHA256 before extraction. Every member path is checked before any extraction:
absolute or escaping names, noncanonical aliases, duplicate names, file/directory
ancestor collisions, NUL truncation, encryption and nonregular file types fail.
The prospective limits are **12 GiB total expanded regular-file bytes** and
**100000 total ZIP entries**, including explicit directories. Actual disk free
space after the ZIP download must be at least **expanded bytes plus 1 GiB** before
extraction. These limits bound this one audit input; they are not a promise that
the entire runner can never exhaust disk space.

Every safe regular file is fully extracted under `unpacked/`, streaming its
original bytes through SHA256 while preserving ZIP CRC checks. The complete
`archive-members.jsonl` contains one `{path,bytes,sha256}` row per regular file,
including both `demand-reuse-evidence/` and `demand-reuse-preflight/` roots.
Directories are counted separately. No archive member is imported or executed.

`provenance.json` uses `pr158.independent-evidence-download.v1` and binds the raw
case, API responses and index. It becomes `verified` only after all members have
been extracted and inventoried. If download or extraction fails, its failure
receipt, original metadata and any partial index remain available. A partial
index is explicitly incomplete; it cannot pass the source or joint gate. The
full ZIP and extracted files stay in the same isolated runner during the audit.

## Independent readers and joint acceptance

The source and metric readers each receive:

```text
--evidence DOWNLOAD/unpacked/demand-reuse-evidence
--repository NATIVE_GIT
--provenance DOWNLOAD/provenance.json
--output COMPACT/source-or-metrics
```

Their output directories must not already exist. Reader stdout/stderr and exit
codes are saved alongside those directories. Failure of one reader does not skip
the other. This permits both source and numerical diagnostics to survive the
first real audit attempt without silently accepting either failure.

The final `finish_demand_reuse_audit.py` gate requires actual successful workflow
outcomes for the frozen-case guard, nonempty light controls, native Git inputs,
complete download and both readers. It checks both raw receipt schemas, positive
check counts, zero findings, and identical actual manifest/protocol/new-head/run
and download-provenance identities. The protocol remains fixed at:

- Raw SHA256: `b248c1a354380931abbd4c493304e2a1c096cbe5689443d630c066315f700719`.
- Canonical SHA256: `36d61da03bdc14f3827687b8d34282173dbc319417ca6b4a49e282bf813a8cfd`.

Only two complete evidence outcomes can yield a verified joint receipt:

1. `complete-AA-AB`: all original required AA and AB evidence is valid.
2. `AA-quality-inconclusive`: complete AA rejected the original quality gate and
   no AB was started or retained.

The metric reader independently reconstructs the original overall and both
execution-order AA medians. It does not change the frozen gate after observing
data. SMOKE and the old failed prefix are excluded from performance samples.
Partial/incomplete evidence, nonzero reader exit, skipped steps, mismatched
inputs and zero-test control suites always fail the joint gate. A verified
receipt describes evidence agreement; it is not a performance-improvement or
adoption decision.

The source reader independently rehashes all extracted regular members against
the complete index and the retained four ELF bodies. It explicitly attributes
the whole-ZIP hash to the separate downloader instead of claiming a second ZIP
read. Original compilation and new execution clocks remain separate. Original
rlib/public-test-body limitations remain in the source reader's report.

## Isolation, retention and current preparation status

The dedicated audit job uses Python 3.12 on Ubuntu 24.04 and has a 120-minute
bound. There is no compiler installation or benchmark execution. It downloads
the original ZIP only once, runs the two readers sequentially, then uploads the
compact independent reports, original reader errors, control logs, raw API
metadata, frozen case, provenance and member index. It does not upload the ZIP
or a duplicate extracted evidence tree. The original large artifact remains the
source object referenced by the frozen case.

Local controls use only small synthetic ZIPs, synthetic API responses and
synthetic reader receipts. They check the new bounds without allocating large
bodies, verify that no API token reaches storage, exercise extraction corruption
and failure retention, and distinguish real complete or AA-inconclusive evidence
from failed/skipped/partial scopes. Their success does not validate the original
experiment. No actual new artifact has been downloaded or audited during this
preparation, and no source-case fields are inferred or invented.
