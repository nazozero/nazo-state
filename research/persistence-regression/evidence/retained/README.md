# Compact complete-path evidence

Measured source: `835a35653b9030727714eb058f1da8a579257e26`. All **152** planned runs are retained: 90 normal,
40 fixed-topology ablations, 10 intrusive diagnostic runs and 12 lifecycle runs.
The prefix candidate is rejected for general adoption; adverse runs are not filtered.

`evidence.jsonl.gz` is a single ordinary gzip-compressed JSONL stream. Each line
contains a file's original path, original SHA-256/size, decoded SHA-256, retained
text SHA-256, optional reduction description, and its UTF-8 `text` content. No
custom numeric encoding is used. `receipt.json` inventories every input and the
four original ZIP identities; `verification.json` records the retained-data check.

## What remains complete

All normal/ablation/lifecycle run objects are unchanged after decompression,
including full warmup and measurement HDR buckets, per-worker timing/completion,
CPU, RSS/PSS, topology maps, disk/lifecycle data, exact-state oracle flags and
failures/stderr. Every manifest, original index and COMPLETE record is retained.
All syscall traces/summary, fault results, and all four analysis outputs are also
retained. The raw 17,040-check validation report is included without alteration.

Separate local evidence is preserved in full: all six allocation-probe JSONs and
their summary; local tests and syscall-fault results; the denied ptrace attempt;
the initial preflight; and every file of local-smoke, local-diagnostic and
local-analysis. The 30 smoke plus 10 local diagnostic runs remain preflight
evidence with their original source/dirty-state/sample limitations. They are not
included in or pooled with the 152 formal runs. No local joint rows are reduced.

## Explicit diagnostic reduction

Each diagnostic run retains its slowest **120 measurement calls** (1% of 12,000)
and **10 warmup calls** (1% of 1,000). Every retained call keeps its own complete
13-value joint row and original worker/operation index. Selection matches the
analysis's stable descending-service sort, including tie order; stage percentiles
are never combined into synthetic calls. All other diagnostic-run fields and the
complete all-call diagnostic summaries remain.

Exactly **130,000 original joint rows become 1,300 retained rows**. The remaining
128,700 joint rows are not in this package. Whole-cohort summary values remain
audited results, but the omitted rows cannot be reconstructed or independently
repartitioned from the summaries. This is **not a full raw diagnostic archive**.
The package check recomputes all ten retained slow-cohort summaries exactly and
performs 15,178 aggregate/oracle/HDR/resource/topology checks;
it does not repeat the raw diagnostic-body checks that require omitted rows.

## Read or verify

From the repository root:

```sh
python3 research/persistence-regression/retain_evidence.py verify
```

The check reads the package and original analysis functions; it runs no workload.
To inspect any retained file directly:

```python
import gzip, json
from pathlib import Path
p = Path("research/persistence-regression/evidence/retained/evidence.jsonl.gz")
with gzip.open(p, "rt") as stream:
    for line in stream:
        record = json.loads(line)
        if record["path"] == "analysis/diagnostic-summary.json":
            print(record["text"])
```

To produce readable files in a new scratch directory:

```sh
python3 research/persistence-regression/retain_evidence.py extract \
  --destination /tmp/nazo-regression-retained
```

`EXTRACTION_RECEIPT.json` records the input bundle hash, source/output paths,
source and retained decoded hashes, extracted hashes, and whether original bytes
were reproduced. Normal gzip files are recompressed; decoded text is exact, but
different zlib versions may produce different compressed bytes. Reduced diagnostic objects are named
`run-NNN.partial.json`, never disguised as complete raw records. Original indexes
remain unchanged and continue to identify original full-data gzip hashes. Thus
the extracted partial tree is not valid input to the full `analyze.py` raw gate.

For the full original gate, obtain all four original Actions ZIPs while available,
verify the receipt's SHA-256 values and use each archive's `extraction_prefix` to
restore the original layout under a new directory:

| Archive | Extract under |
| --- | --- |
| main.zip | `<new-directory>/formal/` |
| ablation.zip | `<new-directory>/formal/` |
| controls.zip | `<new-directory>/formal/controls/` |
| syscalls.zip | `<new-directory>/formal/syscalls/` |

Then run the unchanged full gate:

```sh
python3 research/persistence-regression/analyze.py \
  --evidence <new-directory>/formal --output <new-analysis-directory>
```

The raw artifact references and observed expiration times are in `receipt.json`.
The observed expiration is **2026-12-07 UTC**; later retrieval is not guaranteed.

## Size and integrity

The bundle is **3,151,359 bytes** versus
**7,652,736 bytes** for formal, analysis and separate local
inputs (already including per-run gzip compression), a
**58.82%** reduction before the small receipt/readme files.
Formal plus formal-analysis inputs alone are **6,472,988 bytes**.
All four downloaded ZIPs total **5,268,165 bytes**.
Every archive member was compared to the original formal files before packing.
No source evidence, production file or analyzer was modified or deleted.

Bundle SHA-256: `5cd6dd9840fbdc14431b60cd32ccb76c5788a366e1ef1849dc9ca3187680fe68`.
