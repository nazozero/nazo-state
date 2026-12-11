# TS binding corrected resource run: independent closeout

The first offline audit of original run **48833474090** completed without a parser correction or product rerun: **41,871 assertions, exit 0; 42 exact tests and four actual service-test ELF bodies verified**. The two original ZIPs remain the only raw evidence copies. Study `7c6d34a2a6ebe1e12f362c3289da954a7e6b61e3` tested the exact direct pair `7b434a55b2d6718453ed5857234efed7c9eda8cb` → `8ca3916009a35bfb56f3efea03dcd6edfc7dbb6b`.

Each profile ran the declared **10 parent and 11 candidate isolated tests**. The original parent has an explicitly recorded test-only overlay; its production prefix remains the exact parent. Both source snapshots, actual Rust 1.100.0 compiler commands, release O3/thin-LTO/CGU1/debug1 settings, feature sets, Cargo test artifacts, command order, full source receipts and full actual ELF bodies were independently checked. Source hashing reused the explicitly bound cache for 2,651 objects and hashed only **two newly changed Git blobs**. No second blob fetch, archive download or original product execution was performed.

| Observed quantity | Parent | Candidate |
|---|---:|---:|
| Coordinator size, timeseries-only | 128 B | 120 B |
| Coordinator size, full-service | 144 B | 136 B |
| Waiters size, timeseries-only | 544 B | 544 B |
| Waiters size, full-service | 1,256 B | 1,256 B |
| Reported Coordinator alignment | 8 B | 8 B |
| Bind caller allocations / requested bytes | 1 / 32 B | 0 / 0 B |
| First-dispatch caller allocations / requested bytes | 30 / 11,375 B | 30 / 11,335 B |
| Warm-dispatch caller allocations / requested bytes | 7 / 247 B | 7 / 247 B |
| Bind + first-dispatch caller requested bytes | 11,407 B | 11,335 B |

The allocation rows are identical across the two declared profiles. **All ten original gates pass in each profile.** Deallocation/reallocation raw counters are also retained: bind `[0,0]` in both, first dispatch `[4,4]` in both, warm dispatch `[4,0]` in both. These are caller-thread requested-allocation observations. They do not measure all worker initialization/destruction, allocator metadata, OS thread stacks, CPU, PSS or latency. Waiters alignment was never printed and remains unknown. The eight-byte Coordinator reduction does not shrink observed Waiters size.

The exact test ELFs are larger on the candidate by **82,896 B** (timeseries-only) and **67,640 B** (full-service). Their test rosters differ, so these retained values do not establish production binary bloat or production code-size savings. Production executables must be built and measured in the separately frozen hot study. The four complete bodies remain in the original CI artifacts and need no second archive.

The old run **48831307928** is retained separately: both parent builds failed with the two fixture address-conversion errors, zero exact tests and no completed test ELF. Its full source audit and the initially interrupted/prefix-only review records are preserved. The new successful resource run does not replace that history.

The checked product `0a457b40439fd92f8b18e8275fc6d7bb06031ebc` subsequently changes only private-test lint control flow. It is not silently substituted into this resource run. Any follow-up must retain exact identities and establish its own required ordinary correctness, all-thread and real execution evidence. **This closeout is not performance or integration acceptance.**

Primary report: `fixed-resources-review.first.json`, SHA256 `83a40f821c3d9103b8a331366ccd89160d88e1edf482eca0a57306e9e50fa8d3`. Frozen verifier: `18651d998e17b6c8a9179be63faacbb8b8a4ad63a2b2c422cd72749f057d42e7`. `fixed-resources-closeout.json` provides the raw values and exact evidence references.
