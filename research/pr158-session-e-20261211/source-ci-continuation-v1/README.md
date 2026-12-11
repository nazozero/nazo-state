# Session E: closed source CI evidence

This package records two exact product workflows after their actual completion.
It is evidence only and contains no source modification or performance result.

| Product | Run | Correctness job | Release job | Outcome |
| --- | --- | --- | --- | --- |
| `ef94acbc0f3a0d877c6518db33ef724d8eb6852d` | 48786746247 | 149988968955 | 149988968310 | Both successful |
| `5699fc94e7710cb2545d1ae94d2f4383583ff3f3` | 48789349167 | 149997973831 | 149997973190 | Both successful |

The gzip files decompress to the complete decoded GitHub job log bytes; the
receipts retain both compressed and decoded SHA256 and sizes. The dependency
artifact ZIP from run48786746247 is retained byte for byte. Final run and job
metadata distinguish successful steps from skipped jobs. The intermediate
metadata and first review are also retained; the v2 review is the final count
interpretation, not a replacement of raw observations.

## Search/public-JSON independence

The four complete service suites executed: JSON+Search disabled, JSON-only,
Search enabled with the public JSON service disabled, and core-Search unified
with a reduced service. Their complete named ok counts are respectively
236,235,246,236. Each aggregate summary has one additional actual nested clock
child result (237,236,247,237); those are not extra independent parent test names.

Both Search-only and core-union compile the exact core feature set
`fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`.
Search-only service features are `probabilistic,search,sentinel,timeseries,vector`;
core-union service features are `probabilistic,sentinel,timeseries,vector`.
Neither service includes `json` or `default`. The retained compiler JSON and
separate feature receipts agree, including repeated compiler-artifact rows.

The earlier TTL-test failure for product0de is retained on product ef94's
research path; it is not erased by this successful continuation. A's later
neutral EngineSource/View integration must independently check its actual
feature matrix and cannot substitute these earlier product identities.

## Cosine source candidate

All five new cosine_query_tests and all five retained vector_selection_tests
have actual named ok lines on exact5699. These executed in the unoptimized
test profile with debug information. A separate release job successfully built
the default ThinLTO products and ran its configured inherited gates; some of
its helpers are explicitly debug-built. No result is relabeled as an optimized
Search unit test, a platform matrix, or a power-loss test.

Both workflows skipped optimized-correctness and native-service jobs. Those
are not passes. The cosine candidate's isolated O3/off/CGU128 Search semantic
job and its performance panels are separate new work, not results of these CIs.
The successful source CIs alone establish no throughput, CPU, memory or P99 gain.

`root-byte-check.json` records an additional offline decompression/hash check,
actual ten-name check and dependency-ZIP identity check performed before this
package was committed. It executes no product and does not broaden test scope.
