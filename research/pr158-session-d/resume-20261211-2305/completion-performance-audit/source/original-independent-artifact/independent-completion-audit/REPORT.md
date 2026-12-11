# Independent completion source and lifecycle audit

Status: verified.

Checks: 7282; findings: 0; raw named public oracle executions: 4; retained ELF bodies rehashed: 6.

AA main and concurrent rows bind both process commands to the same original parent server and driver identities. AB rows bind each role to its frozen server and driver.

## Actual lifecycle counts

```json
{
  "AA": {
    "main": {
      "rows": 360,
      "driver_commands_verified": 360,
      "tcp_server_commands_verified": 180,
      "tcp_durable_cells_without_reopen": 120,
      "embedded_durable_reopen_verified": 120
    },
    "identities_exact": {
      "parent": "e87a0011000a51d958f6ed5e1c817c24e2a9faba",
      "peer": "e87a0011000a51d958f6ed5e1c817c24e2a9faba"
    },
    "concurrent": {
      "rows": 72,
      "driver_commands_verified": 72,
      "normal_server_closes_verified": 72,
      "durable_reopens_verified": 48,
      "reopened_server_closes_verified": 48
    }
  },
  "AB": {
    "main": {
      "rows": 360,
      "driver_commands_verified": 360,
      "tcp_server_commands_verified": 180,
      "tcp_durable_cells_without_reopen": 120,
      "embedded_durable_reopen_verified": 120
    },
    "identities_exact": {
      "parent": "e87a0011000a51d958f6ed5e1c817c24e2a9faba",
      "peer": "d5d228eece661e71526b4154a62ac390d3458260"
    },
    "concurrent": {
      "rows": 72,
      "driver_commands_verified": 72,
      "normal_server_closes_verified": 72,
      "durable_reopens_verified": 48,
      "reopened_server_closes_verified": 48
    }
  }
}
```

## Boundaries

- No performance metrics or histograms are recomputed here.
- Four actual public oracle names and successful outputs are verified; their ELF bodies and rlib bodies were not retained in this artifact.
- Raw source semantic scope is inherited from the prior independent e87/d5 audit after rechecking all common source hashes.
- Main TCP performance cells do not reopen, including Write/Sync cells; main embedded durable cells and the separate concurrent TCP cells check normal reopen.
- Main TCP rows do not retain an owned-server close journal. Their successful driver/runner exits are not relabelled as independently observed server EOF/exit0.
- The public TCP oracle checks recovered FCALL; the public embedded oracle checks recovered data but does not invoke FCALL after reopen.
- Normal acknowledged close/reopen is not a crash/power-loss experiment; raw durable-store directories are not retained.
- No internal pending-count instrumentation exists in this performance artifact, so it does not itself observe pending > 1.
