# Session E: independent continuation and longer KNN tail windows

The first real paired study, run `48764031798` at research `860f8998`, completed
the baseline preflights, early A/A, 32 parent-alias cross-node comparisons, KNN
preflight, 80 cross-node comparisons, all ten KNN A/A cases and all ten KNN A/B
cases. It then built/preflighted JSON and stopped at the declared JSON A/A gate:
the ordinary TCP KV CPU/op paired median was **0.9227498813282976**, outside
`[0.95, 1.05]`. The exact JSON candidate had not entered an A/B interval.
Vector and refresh candidates had not been built. The complete original ZIP
SHA256 is `14527815d7a30ec5d2e4f1701bbea9d90cd71a6e92a461b33943af765b7a2c99`.
None of these observations is discarded, adjusted, or replaced by this study.

`continuation_study.py` is a separate, preregistered wrapper around the existing
builder, immutable artifact handling, drivers and paired analyzer. Product
commits, data models, semantic checks, profiles and feature closures stay fixed.
The initial `ci_study.py` entry point retains its original default protocol.

| Independent job | Cases | A/A | A/B | Pure timed intervals |
| --- | --- | --- | --- | --- |
| JSON | Original complete 9-case panel | 6 pairs x 5s | 6 pairs x 5s | 1080s |
| Vector | Original complete 8-case panel | 6 pairs x 5s | 6 pairs x 5s | 960s |
| Refresh boundary | Original complete 6-case panel | 6 pairs x 5s | 6 pairs x 5s | 720s |
| KNN tail/control | Native low-dimensional Hash, TCP counterpart, near-N K, ordinary Native KV | 4 pairs x 20s | 4 pairs x 20s | 1280s |

The JSON/Vector/refresh jobs retain every original case and ordinary Native,
EmbeddedCommands and TCP control. Longer intervals and balanced six-pair order
address the concrete one-second A/A failure. They are independent jobs so an
unrelated panel's failure cannot prevent collecting another panel's declared
evidence. Within each job any original A/A metric gate failure still stops A/B;
there is no automatic retry, relaxed threshold, subtraction or winner selection.

The KNN continuation exists for two specific remaining risks. Every original
KNN query sample contained fewer than 10,000 operations, and ordinary Native KV
had a paired median P99 ratio of 1.144444 while throughput/CPU remained near 1.
The selected four cases explicitly retain that unfavorable control and the
near-N negative control while extending the two slow representative query
paths. Other original KNN cases and their sample tails remain in the first
study; they are not silently replaced by the selected continuation.

Every run reports operation counts and whether it reaches a 10,000-sample
reporting floor. This floor is a disclosure rule, not a confidence guarantee or
a reason to hide a sample. Below-floor tails are descriptive only. Even above
the floor, repeat consistency and ordinary controls must be assessed before
claiming tail stability.

Each job builds only its exact parent and candidate serially at one absolute
source path on one runner, freezes the full dependency and executable identities,
runs both common preflights, then executes A/A immediately before A/B. Job timeout
is 55 minutes; script budget is 52 minutes, with per-build/link/panel limits.
All successful and failed artifacts are retained. Different jobs' absolute
levels are not compared or pooled. No local heavy-work lock is bypassed.

Native/Embedded CPU includes the identical correctness driver; TCP server and
client costs are separate. Memory snapshots include driver buffers and retained
allocator pages. The earlier cross-node proof is reused for the unchanged KNN
source: three Memory primaries, RESP2/3, Hash/JSON, dimension 2, FLOAT32 L2,
64 exact FLAT comparisons and 16 observed HNSW equivalence comparisons. It does
not prove ANN recall, durable cluster recovery, high-dimensional or arbitrary
metric cross-node equivalence. This continuation adds no such claim.
