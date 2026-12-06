# Decision: do not adopt the Memory receive cap

The independent TCP Memory experiment completed 96 fresh server processes, checking 9,600,000 small replies and 63,000 successful large SET NX / full-value GET / DEL cycles. The cap is not included in production code. The results do not qualify #124 for a broad performance or merge claim.

| Large cycles scheduled/s | Same-binary A/A: small scheduled P99.9 paired range | 64 KiB cap / #124: P99.9 paired median [range] | Pairs with lower tail |
|---:|---:|---:|---:|
| 0 | 0.041–12.494× | 0.527× [0.078–1.619] | 4/6 |
| 50 | 0.380–53.283× | 2.291× [0.132–3.713] | 1/6 |
| 200 | 0.048–2.535× | 0.791× [0.073–3.663] | 4/6 |
| 800 | 0.107–64.311× | 0.443× [0.036–10.101] | 5/6 |

The low-rate mixed profile moved in the wrong direction in five of six A/B pairs. The same-binary tails also moved substantially with and without large operations, so the data do not prove that either an apparent gain or regression was caused by the cap. Rounded median CPU ratios for the four A/B profiles were 1.004, 0.996, 1.012 and 1.003; median total drain ratios rounded to 1.000. This is not evidence that large operations can never delay small ones. It is evidence against treating a single tail comparison on this host as a merge gate. Do not extrapolate to multi-reactor service, high sustained utilization or Sync.

Next decision-bearing test: measure exact #124 vs main with identical arrival schedules on a runner whose A/A controls are stable, then isolate time before actual send, within server receive/command/reply, and after the reply reaches the socket. Reuse separate sockets and keep the low-frequency large-object case. Do not replace planned-arrival-to-reply tails with send-to-reply tails.


Source baseline: `39602e3be87cb399e50734d4b246d1dcbe084c05`. The service runs on CPU 0 with one reactor; the client uses CPUs 1–3. CPU affinity is not physical host exclusivity. Each trial is a fresh service process, seeded and warmed with 1,000 successful small reads. There is no durability mode change.

The small stream schedules 100,000 GETs at 40,000/s and checks every 64-byte response. On another socket, at 0, 50, 200 or 800 scheduled cycles/s, each large cycle verifies successful SET NX, exact 512 KiB GET bytes, and DEL returning 1. Values alternate, and the final GET must be absent. A large connection cannot start a cycle until its previous cycle completes; we record the schedule-to-completion time and let all cycles drain. Each profile uses six pairs with order alternated by round. Compare the same executable against itself before comparing the experimental receive cap. Use the planned-arrival-to-reply tail for the small stream, not just the interval after the client starts its send. Before-send and after-send quantiles are reported separately and are not additive.

The intervention caps the Memory receive quantum at 64 KiB instead of up to 256 KiB, leaving the initial 16 KiB quantum, frame size, reply policy, shared-store atomicity, and Write/Sync receive path unchanged. It probes one possible head-of-line component: a large memory-mode receive monopolizing part of one reactor step. The cap cannot bound CPU elsewhere in command execution or in the client. The experiment does not directly measure Redis, Valkey, a multi-reactor service, or filesystem durability.

Do not infer improvements from a lower median alone if the A/A pairs are unstable. A candidate also needs no new adverse ordinary-path, bulk-drain or resource result before adoption. No bulk-cycle P99.9 is qualified: even the largest population is only 2,000 cycles per process. Those figures are descriptive only.

## Reproduction

Use Rust 1.100.0 with the repository lockfile. Build the server using `cargo build --release --locked -p nazo-state-server`, copy the executable to `base`, apply the research patch with `git apply --unidiff-zero memory-recv-64k.patch`, rebuild from the same path with identical settings, and copy to `bounded`. Place them with the files below outside the repo. The driver is derived from the archived #124 queue control. With four eligible logical CPUs numbered 0–3:

```sh
g++ -O2 -pthread -std=c++17 mixed.cc -o mixed
python3 mixed.py 100000 > mixed-aa.jsonl
python3 mixed.py 100000 base bounded > mixed-ab.jsonl
python3 summarize-mixed.py mixed-aa.jsonl
python3 summarize-mixed.py mixed-ab.jsonl
```

The JSONL files preserve every trial's counts, timing quantiles and process CPU ticks; they do not contain individual per-request timestamps.

The experimental binary also passed `cargo test --locked -p nazo-state-server` (16 unit and 8 TCP integration tests). The passing tests do not override the performance decision.
