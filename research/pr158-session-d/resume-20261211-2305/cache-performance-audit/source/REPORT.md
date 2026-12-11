# Independent cache source and lifecycle audit

Status: verified

Checks: 12075; findings: 0.

Observed producer status: complete

## Actual invocation and close/reopen counts

```json
{
  "AA": {
    "actual_driver_outputs_bound": 384,
    "embedded_durable_reopens_verified": 48,
    "tcp_server_commands_and_normal_closes_verified": 192,
    "tcp_durable_reopens_verified": 48
  },
  "AB": {
    "actual_driver_outputs_bound": 384,
    "embedded_durable_reopens_verified": 48,
    "tcp_server_commands_and_normal_closes_verified": 192,
    "tcp_durable_reopens_verified": 48
  },
  "cell_bindings_sha256": "7f976c500ad5ae252d322f5aef0f700eb051de384255d31b6a74475eaecc0a3b"
}
```

## Boundaries

- Verified means the recorded result is faithfully checked; an inconclusive AA result does not establish a performance improvement.
- Retained server/driver/startup ELF bytes are rehashed. If public-oracle ELF or rlib bodies are absent, their recorded digests are not independent body verification.
- Normal acknowledged native-store close/reopen is checked. This is not a crash or power-loss experiment.
- The main cache TCP durable cells own and reopen their servers; the older completion study has a different boundary.
- Phase clocks, histograms, CPU accounting, frozen plans and AA numeric admission are independently checked by the separate metrics reader.
- Original b73 compile-failure evidence remains separate; this audit reads only the corrected frozen 8296 run.
