# R7 source gate: one fixed-tree native coordinate system

This is a separate new candidate after the completed R5 native matrix and
R6 evidence. It does not change the earlier dynamic source, binary or
measurements. The exact Rust version is 1.100.0, Edition 2024.

The candidate uses a fixed balanced heap tree of row labels. It stores the
current derivative of actual incidence at each tree edge and the subtree
sums of row tags. There is no reference selection, sparse/dense container
threshold, topology-learning phase or history log. The independent native
map remains authoritative for keys and owned non-Clone payloads.

The `boundary/` crate may depend on the unchanged `dynamic/` crate's public
operation contract, trace and eager/reference peers. Only the new package's
tests are executed; no historical test campaign is repeated. The new build
has its own target directory and binary. A source reviewer must inspect the
fixed-tree identity, native lifecycle behavior, literal oracle and the actual
measurement path before timing evidence is accepted.

After this source and its review are published, run exactly once:

```sh
python3 research/issue24-round5/scripts/run_boundary_checks.py
```

The finite driver records Rust version, formatting, all new package tests,
strict all-target Clippy and release compilation. It runs no benchmark.
It hashes `.rs`, `.toml` and `.lock` files of the candidate and the unchanged
path dependency plus its own driver before and after execution. The result
is `evidence/boundary-checks.json`; it refuses to overwrite that receipt.
Each command has a 60-second limit. Preserve any failure and publish a
targeted source correction before a new execution. Successful old checks
are not evidence that this new coordinate system has been executed.

Only after the new gate succeeds, freeze a separate finite measurement
contract with exact shapes, descriptors, seeds, operation counts, controls
and source/binary hashes. Required discriminators are constant nonzero and
zero incidence, a tree-aligned subtree, contiguous label intervals and
irregular incidence. Native churn and pure-point controls must be included.
Count actual current derivative support, not only initial structure. A
favorable tree-aligned result cannot be substituted for arbitrary dense
relations; retain all adverse results and do not tune/replay the matrix.

The proof-only path/Fenwick alternative, general invertible transform and
multi-period extension supply no new executable evidence. The candidate
does not add concurrency, durable transactions, general TTL, arbitrary
label-domain growth or free global basis conversion.
