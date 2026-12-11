# Session F: Cluster health without repeated owner lookups

This commit ports only the measured `State::healthy` optimization and its four existing equivalence tests onto production base `4b416d3c74691510a3a2bec69d119de93d9d2979`. It does not add a cache or a state invalidation mechanism. The published State invariant already makes nonempty primary bitmaps exactly match the owner set; one node scan therefore replaces repeated BTreeMap lookup for every slot. Coverage, quorum, failure flags, and the local-node exception remain.

## Observed result and limits

The isolated performance comparison remains `3207c15d75d926846fde6d3e368d4de81a4dca3d` versus exactly this healthy-function hunk. It is not a measurement of the full 4b composition or the latest A integration. Run [48771154880](https://github.com/nazozero/nazo-state/actions/runs/48771154880) used Rust 1.100.0, full features, O3/LTO-off/debug0/CGU128, sequential builds and measurements on one 4-logical-CPU / 2-SMT-core runner. All 96 cells were independently recomputed. Eight A/A case medians passed the predeclared gate before any A/B.

| Three-primary Cluster case | Paired throughput B/A median | Paired batch P99 change | Paired total CPU/command change |
| --- | ---: | ---: | ---: |
| GET, 1 client | 16.6916x | -94.1516% | -94.1828% |
| GET, 4 clients | 18.4612x | -94.2380% | -94.6359% |
| MIX50, 1 client | 16.4724x | -94.5247% | -94.0995% |
| MIX50, 4 clients | 18.4331x | -94.3872% | -94.6369% |

Every cell uses real loopback TCP and exact reply/final-state checks, 64 keys/client, 32-byte values, pipeline 16, and one slot owner. CPU includes all three service processes. The sample floor made baseline Cluster cells last about 3.1 seconds and candidate cells about 1 second; both followed the same time/sample budget. P99 is closed-loop batch latency, not single-operation or open-loop production latency. No physical-core exclusivity, full distributed convergence, or durability-throughput claim follows.

All adverse controls are retained: standalone MIX50/C1 paired throughput median -1.3576%, CPU +1.5643%, and a -16.3882% throughput pair; memory endpoints fluctuate in both directions. A/A Cluster GET/C4 had a P99 median -14.1809% and a -28.2804% individual pair. There was no filtering, threshold adjustment, A/A subtraction, or load rerun. See [the full review](review.md), [machine review](review.json), and [raw evidence](raw-evidence.tar.xz).

## Preserved correctness evidence

The four common health tests include 4,096 three-node role/layout/coverage/failure/freshness/fence combinations, 2,048 five-primary combinations, and explicit slot/role transitions. Their source is byte-identical to the already executed parent/candidate test source, SHA256 `bb380ec6c50b526de784347c62634bae0ef168cfa33c4879891b13122cfe22a5`. `semantic/` retains the original parent results and the original composed-candidate results plus all eight relevant logs. The composed candidate had other independent F correctness fixes, as the receipts show. These O0 libtest observations are distinct from the two O3 service performance binaries. New publication-tree CI is required separately.

## Recompute offline

`raw-evidence.tar.xz` preserves every original artifact member except the two approximately 75MB service ELFs: 1,956 of 1,958 members, including the actual wire-driver ELF, all measurements, histograms, compiler manifests, build logs, topology snapshots and frozen harness inputs. `original-members.json` records all member hashes and exactly which two are omitted. The complete original ZIP was streamed and rehashed during review; it remains available through the run artifact and the local checkpoint. Retained-only mode explicitly labels the two service ELFs as recorded identities rather than claiming to rehash their absent bytes. The 276 dependency binaries omitted by the original workflow also remain a stated limit.

From the repository root, after fetching the health research branch so both immutable base 3207 and harness 7411 objects are available:

```bash
mkdir -p /tmp/nazo-f-health-evidence
tar -xJf research/pr158-session-f/20261211/cluster-health/raw-evidence.tar.xz -C /tmp/nazo-f-health-evidence
python3 research/pr158-session-f/20261211/cluster-health/review.py --retained-only \
  --repo . --artifact-dir /tmp/nazo-f-health-evidence \
  --original-members research/pr158-session-f/20261211/cluster-health/original-members.json \
  --retained-archive research/pr158-session-f/20261211/cluster-health/raw-evidence.tar.xz \
  --output /tmp/nazo-f-health-review.json
```

The independent reviewer does not call the original measurement summarizer, compile Rust, start a service, or execute a recorded binary. Full-ZIP mode and retained-only mode were both executed successfully and produced identical performance numbers. Full details, exact hashes, sample counts, all pairs, and limitations are in `review.md` and `evidence-index.json`.
