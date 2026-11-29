# Recovery checkpoint R2: C1 accepted, direct structures prioritized

Branch `research/34-observation-round6`; no main merge.
Parent Q5 `b2d44bb17dd83dab6396c24504306b1cb71eec11`.
R0 `aa5a15cff50721c072dae3f727d5c1be58e82062`.
R1 `81c3335db42287880aedf10ca2daa792a4142ed7`.
C1 measured source R1a `fb36243217146078742078e290151b63f491d231`.

Read `DECISION.md`, then `theory/SEMANTICS_AND_COST.md`. The user's minimum
necessary-cost objective supersedes any novelty requirement. C1 is finished,
accepted, independently recomputed, and archived: 300 processes / 5,580 rows.
The separate census has 32 snapshots. No C1 benchmark remains running.

The address route eliminates a real bounded native-hash dependency but loses
ordinary large-table read/churn to direct inline HashMap; it also has a 16x
adversarial slot-allocation example and a finite window. Stop developing it.
Full Rust implementation remains R1, 14 tests/strict Clippy passed. Review fixes
before R1 include panic cleanup, shift decode and a true single free list.

## Only remaining measurement decision

Cached full hash can trade 8 bytes per record for avoided hashing on relocation.
C1 short u64 keys do not settle the generic long-key choice. Run the focused
3-control/3-balanced-round plan (18 processes, 306 rows):

```
python3 research/observation-round6/measurement/runner.py --source EXACT_R2_COMMIT --plan research/observation-round6/measurement/plan-key-cost.json --name c2-key-cost --cpu 0 --target native
```

The source is the commit containing this checkpoint. Rust code is unchanged
from C1; only the new plan and reports/results were added. Cases: bytes64
n=16,384 and complete collisions n=128. Do not repeat all ten C1 controls.
After C2, freeze its evidence, finish the Chinese report and draft review PR,
update #34, and stop optional testing. Preserve semantic/performance limits.

## Reproduction / storage

`measurement/runner.py` binds exact source and ELF, executes serially and
checks all aggregate results. It filters Cargo metadata to the actual host;
this resolved an R1 pre-run offline metadata error, not a failed timing trial.
Raw C1 streams are losslessly packed in `raw-runs.tar.gz`; original manifest
hashes remain valid. `review/audit_measurement.py` supports archived streams.
Use `measurement/pack_results.py` only on an accepted finished campaign.
No PMU/physical-core exclusivity/single-request tail claims are established.
