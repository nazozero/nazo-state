# First Cluster-health experiment: invalid connection limit

Run 48764712902 completed the same-path full O3 parent/candidate builds, wire-driver build, and source/profile/feature/dependency checks. It completed two standalone MIX50 one-client A/A cells, then stopped at the four-client GET readiness barrier. Two drivers reported UnexpectedEof. No A/B fixture ran and no performance gain is claimed.

The harness incorrectly interpreted the server CLI second positional argument as a worker count and passed the owner CPU-mask length (1). The actual 3207 server run() contract is `LOOPBACK:PORT CONNECTION_LIMIT`; its parser validates and passes that bound to admission::serve. This limited the service to one concurrent connection, so the four-client fixture was invalid. The harness now passes a fixed connection limit of 128 on every node and every arm, independently of affinity, and records the field with its correct name. Production source, healthy-only candidate patch, driver, A/A thresholds, paired schedule, and workload remain unchanged.

The complete original artifact is referenced by ID and ZIP SHA. original-evidence.json preserves exact raw JSON/log/histogram text with per-file hashes, including the two incomplete-panel A/A cells and the failed cell. These data are not pooled into a later experiment.
