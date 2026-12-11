# Exact in-place cosine product: completed normal CI

Product `8aa3052c902ba23257fcc59b21bb217742c8c6cc`, tree `5da5ff82ad607e01e3f4b5200bdfd93af3a2825f`, parent `5699fc94e7710cb2545d1ae94d2f4383583ff3f3`. [Normal CI 48799029890](https://github.com/nazozero/nazo-state/actions/runs/48799029890) completed successfully. Both actual correctness and release-correctness jobs passed; optimized-correctness and native-service were skipped.

The raw logs, byte/hash receipts, GitHub metadata, source-only review and independent named-test review are retained here without alteration. Six cosine tests and the five inherited selection tests actually passed in the O0 test profile. These are not optimized test executions or performance evidence.

## Release profile clarification

The historical `ci-independent-review.json` uses the phrase “Default ThinLTO release”. The actual workflow adds `--config "$SERVICE_CGU"`, where `SERVICE_CGU` is `profile.release.package.nazo-state-server.codegen-units=128`. Therefore the precise description is **ThinLTO release with a service-package CGU128 override**, not an entirely default CGU1 release build. The same omitted qualification applies to the earlier ef94 and 5699 normal CI descriptions. [The explicit source receipts](../normal-ci-profile-clarification.json) identify all three workflow blobs and command lines. Raw review and log bytes remain unchanged so the correction is visible.

The later independent exact-source O3 eleven-test semantic gate and incremental 5699-to-8aa performance study are separate evidence. Success here does not establish throughput, latency, memory, cross-node benefit, default-profile performance, or latest-A-tree integration correctness.
