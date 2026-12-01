# Fixed candidate service admission and connection reclamation

These guest-local results test ce9613752e4dcde5eaca050302e612e53300a7e2. The frozen source manifest verified 130 entries. The SHA-256 of each live service executable matched F's release receipt, 0fbfb64d49ff960214e28e863bb10d13472a161302a5a0a44e726d2b0b53f675. The original Rust driver came from 49d1cd59afd024985e770cdaa101c49a762d3615. Its rebuilt executable SHA-256 was 218174e4c20f30c6ef2ef539d61a4e3dc337b4900a5b637b6e0733e3b7910f65. The 1.100.0 compiler, source and lock identities, visible CPUs and local ext4 storage are in local-environment.json. The common flock serialized participating timed runs. Physical CPU exclusivity, cgroup ancestor quotas and power-loss behavior are unknown.

## Admission

The unchanged driver seeds 8192 binary keys, offers 80/20 GET/SET against 64 clients with 384 extra idle peers, then verifies every key. The common four-CPU allowance covers service, load and observer. Service CPU comes from process tick deltas in the measured workload. The driver CPU includes the busy-spinning producer and workers. The per-attempt records preserve all five delay histograms, the denominator, deferred completions and lifecycle CPU. Short runs lack a minute-scale memory series. Each row is an independently started service, listed in admission order.

| Mode | Offered/s | Offered | Completed before cutoff | E2E P95 / P99 / P99.9 (ms) | Service / driver µs per completion |
| --- | ---: | ---: | ---: | --- | --- |
| Memory | 40000 | 200000 | 198642 | 78.971 / 142.082 / 179.962 | 13.25 / 42.70 |
| Memory | 40000 | 200000 | 199947 | 2.845 / 47.809 / 110.625 | 11.60 / 39.53 |
| Memory | 20000 | 100000 | 99999 | 1.140 / 30.654 / 73.990 | 12.90 / 65.93 |
| Memory | 20000 | 100000 | 99999 | 97.321 / 270.533 / 342.622 | 13.80 / 71.57 |
| Sync | 250 | 7500 | 7500 | 2.118 / 8.741 / insufficient | 140.00 / 4167.08 |
| Sync | 250 | 7500 | 7500 | 2.451 / 13.943 / insufficient | 136.00 / 4171.68 |

Every offered operation drained with zero rejects and errors, and all six oracles passed. The prespecified two-pass 99.9% cutoff rule admitted 20000/s on Memory and 250/s on Sync on this guest. The first Memory 40000/s trial missed the gate, and the adverse tail remained visible even at 20000/s. The Sync observations apply to a small fraction of one core's active service time under the deliberately low offered rate. They cannot establish capacity or a physical storage SLO. The main client measured due-to-reply and four component boundaries, with no separate engine/epoll/fdatasync timestamp and no split of its aggregate histogram by command.

## Two-cycle socket and resource control

Each mode verified 256 responses of 512 KiB each through eight temporarily paused readers across two cycles, giving 128 MiB of verified reply payload. The normal GET client separately offered 20000 requests during five two-second windows and verified every response. Both keys were deleted. The final measurements used the initial server PID and boot-relative process start tick.

| Mode | Elapsed | GET before cutoff | Server FD before / final | Sampled server peak RSS / PSS (KiB) | Server PSS before / final (KiB) | Residual non-listener TCP sockets |
| --- | ---: | ---: | --- | --- | --- | ---: |
| Memory | 72.77 s | 19998/20000 | 5 / 5 | 6696 / 6058 | 720 / 862 | 0 |
| Sync | 71.84 s | 19999/20000 | 8 / 8 | 6632 / 5989 | 665 / 854 | 0 |

Both server endpoints recovered their baseline FD count and had zero residual TCP payload queue. Remaining process memory is explicitly retained above. Full client/observer costs, TCP component values and sampled steady and peak values are present in the raw JSONL. See resource-preregistration.md for the command and workload. These two single-process exercises supply finite-work resource evidence. Separate one-hour runs on independently built release ELFs have their own preregistrations and receipts.

## Reproduction

Compile the service on the frozen SHA and the load generator from its original manifest using separate target directories. Use unique output directories and a real filesystem for Sync. The CI job stores its actual newly built ELF identities. For a complete hour omit the admission-only flag.

```sh
(cd "$CANDIDATE_SRC" && python3 tools/source_manifest.py check && cargo +1.100.0 build --release --workspace --locked)
cargo +1.100.0 build --release --locked --manifest-path "$DRIVER_SRC/research/75-service/Cargo.toml" --features bench --bin service-load --target-dir "$DRIVER_BUILD"
FROZEN=ce9613752e4dcde5eaca050302e612e53300a7e2
python3 long/run.py --source "$FROZEN" --candidate "$CANDIDATE_SRC/target/release/nazo-state-server" --load "$DRIVER_BUILD/release/service-load" --mode memory --out "$FRESH_MEMORY_RESULTS" --only-admission
python3 long/run.py --source "$FROZEN" --candidate "$CANDIDATE_SRC/target/release/nazo-state-server" --load "$DRIVER_BUILD/release/service-load" --mode sync --out "$FRESH_SYNC_RESULTS" --data-root "$FRESH_DURABLE_DIR" --only-admission
python3 long/summarize.py "$FRESH_MEMORY_RESULTS"
python3 long/summarize.py "$FRESH_SYNC_RESULTS"
```
