# Session E: exact in-place source optimized semantic evidence

The dedicated semantic job [150042260123](https://github.com/nazozero/nazo-state/actions/runs/48802012398/job/150042260123) succeeded on attempt 1 of run 48802012398. Research workflow head is `7b8f29c0d1ab262fc8019a875e0ef7247dc70d56`; the tested product source is exactly `8aa3052c902ba23257fcc59b21bb217742c8c6cc`, tree `5da5ff82ad607e01e3f4b5200bdfd93af3a2825f`. This is the new in-place query-normalization source. It is separate from the older scalar candidate `5699fc94…` and does not replace any earlier AA rejection.

## Verified result

The raw libtest output contains 60 distinct Search tests, all successful, including exactly six cosine tests and five vector-selection tests. Zero tests failed or were ignored; 175 non-Search tests were filtered out and are not counted as executed. The exact eleven required names are retained in `semantic-independent-review.json` and the original output. All 2,421 tracked file records are identical before and after the job.

The actual core compiler artifact and verbose rustc command independently establish Rust 1.100.0, opt-level 3, LTO off, debug 0, codegen-units 128, test mode, and the exact eight-feature core closure (`fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`). The compiler artifact executable path equals both the recorded test executable and the path in the verbose libtest invocation. This is evidence of actual optimized test execution, independent of normal CI labels or default release settings.

All 44 declared raw stream hashes/sizes and all 45 ZIP members were checked. Artifact 16532090542 is retained byte for byte as `cosine-inplace-semantics-48802012398.zip`: 401,475 bytes, SHA-256 `c597f24d87cfc6a3f7f6195a46e8392c007d0411ed461467367b2e7e180c78c4`. The workflow excluded the test ELF; its recorded identity remains in the result and its compiler/execution binding was checked, but no rehash of excluded ELF bytes is claimed.

## Reproduction and scope

Run `python3 verify_package.py`, then `python3 verify_semantic_archive.py`. These independent reviewers read retained records only. They do not compile or execute any product, archived harness, or ELF. The original scalar reviewer provenance is recorded in the adapted review. Raw completed-job logs and exact run/job/artifact metadata snapshots are included; the performance jobs were still running at the metadata snapshot and have no conclusions in this package.

No retry or parameter change occurred. This semantic pass establishes the exercised functional equivalence checks; it is not a performance result or a claim that all possible inputs were exhaustively proved.
