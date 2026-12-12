# Native service bridge semantic gate r1

Source-only helper. Common/candidate have the identical Native-only parent 3213d1caf9c53f4765212f7211ca6ac4badfb5c7, whose parent is c776ac89d4a645539c3fa47358a83733aeb9d73c. The sole incremental production difference is server Memory::Engine::put. Two new server oracle files are identical; inherited Native core oracles stay identical.

Six controls run 44 exact positives: 8+8+6 per arm. Two freshly built negative controls must fail at the pinned deadline assertion or missing-service-Search expect_err call. Neither compile failure nor unrelated panic qualifies. Full, service-minus-Search/core-Search-unified and bare are distinct configurations. Bare is not full-minus-Search. Actual server libtest and core dependency features/profile are checked independently. No normal-build or performance acceptance is performed here.

owned.py, Cargo parser, outer supervisor cleanup and safe-upload tail are unchanged. Metadata is no-deps source inventory only; service feature arguments belong to the selected package build, not workspace-root metadata. Every cell owns a fresh target and preserves its actual ELF body. Raw compiler versions, exact tests/exits, source manifests, freshness and both package feature sets are independently reparsed.

The oracles include real active Search replies, deadline/NO-EVICT/WATCH, expiry controls, observer fault injection, real subexpiry scheduling and Primary enable after actual empty Command::capture through service/native/singleton writes, with exact fallback backlog bytes. That last case is not a live peer or FULLRESYNC test. No new concurrent source-guard proof or durability claim is inferred. f1/c776 Native-only evidence is not relabelled bridge evidence.
