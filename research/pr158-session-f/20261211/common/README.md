# Session F: distributed correctness evidence

Base: `3207c15d75d926846fde6d3e368d4de81a4dca3d`.

The same 16 correctness tests ran as separate exact processes: parent 9 passed and 7 expected failures; candidate 16 passed. Four Cluster health reference tests passed on both sides, covering 6,144 enumeration cases and transition controls. The composed candidate passed all 146 library tests. There were no build warnings, errors or test timeouts.

Each product fix is published separately. Each focused group ran independently on one composed O0/debug0 libtest; the publication trees were not individually fully rebuilt. No performance, reduced-feature, physical power-loss or complete distributed-proof claim follows from this correctness gate.

The two complete tested source patches independently apply to the base. The parent includes a behavior-equivalent Primary worker-launch extraction. The candidate also records the unmeasured health optimization and additive checked TimeSeries topology interface; this archive establishes source identity and does not accept a performance result.

Reproduce using Rust 1.100.0/Cargo.lock, the recorded Cargo command and exact test names with `--exact --nocapture --test-threads=1`. All sockets are loopback. Filesystem failures, native transitions and reopen paths are real. Role tests replace upstream launch with a noop while exercising actual admission, native role publication and direct/EXEC paths. Worker tests inject an unwind into the actual launcher.

The host wall clock differed from the clock tool. Filtered result `clock_reference_utc` values identify an external clock sample preceding launch, not exact child start times. Monotonic durations are diagnostic only.
