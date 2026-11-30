# Independent P10 numeric review

## Evidence and result

Raw evidence and the author's derived numbers match independent reconstruction. This is an arithmetic/integrity finding; performance adoption must retain the positive and adverse observations below.

Source: 1b8be0e032726016f4327ec70a4fd7781330f3de. Normal ELF SHA-256: e0d9aa15e540a948b51a6e729e7560bcb5cf3aa36db3f10436461eeb2d1ccacc.

192 completed unique processes; 2,496,000,000 measured public calls; 62,400,000 warmup calls; 1,248,000,000 exact latency samples. All 384 raw gzip streams, attempt argv/plan/source/ELF identities and compact copies were checked. No engine process or observation was rerun.

CPU qualification: 192/192 measurement phases. 0 total unqualified warmup/measurement phases are preserved in the JSON with raw causes. No values were clipped, rescaled or replaced.

## Every condition: direct paired ratios

Cells list r0/r1/r2 candidate divided by baseline. Higher throughput is better; lower CPU/tails are better. A CPU cell with any unqualified pair has *. Absent roles are —.

| Condition | TP | CPU/op | Read P99.9 | Write P99.9 | Read pair P99.9 | Write pair P99.9 |
|---|---:|---:|---:|---:|---:|---:|
| random64-mixed20-t4 | 0.9089/1.119/1.064 | 1.114/0.8673/0.9909 | 0.9806/0.7406/1.163 | 0.9533/0.7825/1.13 | — | — |
| random64-mixed_ro10-t4 | 1.041/1.063/1.374 | 0.9063/0.9262/0.6835 | 1.084/0.6376/0.6831 | 1.157/0.7108/0.6805 | 0.3722/0.621/0.163 | 1.059/0.8192/0.8836 |
| random64-mixed_ro5-t4 | 1.067/1.311/1.351 | 0.9953/0.7628/0.7436 | 0.8997/1.325/1.544 | 1.008/1.598/1.65 | 0.8156/0.9519/4.052 | 1.046/6.292/1.372 |
| stable4096-mixed_ro5-t4 | 0.9637/0.9748/0.9355 | 1.036/1.051/1.085 | 1.074/0.7344/1.004 | 1.187/0.5515/1.121 | 1.014/0.5227/0.9873 | 1.072/0.6886/1.077 |
| stable64-mixed20-t4 | 0.6456/1.181/0.8907 | 1.682/0.8436/0.9877 | 0.4356/1.091/0.4058 | 0.7359/1.064/0.897 | — | — |
| stable64-mixed50-t1 | 0.9992/0.9241/1.129 | 1.001/1.082/0.8858 | 0.372/1/0.2661 | 0.7786/0.9643/0.6054 | — | — |
| stable64-mixed50-t4 | 1.396/0.8571/1.225 | 0.702/1.18/0.8175 | 1.144/0.9429/1.389 | 1.067/0.9478/1.262 | — | — |
| stable64-mixed_ro10-t1 | 1.145/1.05/0.685 | 0.9106/0.9519/1.42 | 1.068/0.9049/1.769 | 1.016/0.8941/1.886 | 2.447/0.772/3.117 | 0.977/0.5235/0.9051 |
| stable64-mixed_ro10-t4 | 0.9784/0.8282/0.8606 | 1.061/1.152/1.225 | 0.8296/1.437/1.23 | 0.9726/1.614/1.366 | 0.8973/0.979/0.864 | 0.9721/1.033/1.066 |
| stable64-mixed_ro5-t1 | 1.052/0.9022/0.9234 | 0.9505/1.108/1.084 | 1.047/1.532/3.235 | 1.014/1.761/3.584 | 1.02/3.326/22.43 | 1.295/10.1/20.6 |
| stable64-mixed_ro5-t4 | 1.115/1.084/0.8696 | 0.9564/0.8155/1.176 | 1.37/0.8839/1.188 | 1.328/0.9085/1.105 | 0.4915/0.2623/1.034 | 1.375/0.9345/1.147 |
| stable64-read-t1 | 1.004/0.9958/0.5797 | 0.9965/1.004/1.67 | 25.18/1.076/0.2387 | — | — | — |
| stable64-read-t4 | 1.253/1.091/0.6934 | 0.9069/1.141/1.541 | 0.7767/0.7703/0.9572 | — | — | — |
| stable64-ro50-t4 | 1.169/1.059/1.171 | 0.8639/0.9056/0.9184 | 1.272/1.393/0.8996 | 1.354/1.749/1.175 | 0.2101/1.478/0.1951 | 1.222/7.147/0.9829 |
| stable64-write-t4 | 0.8485/1.135/1.041 | 1.162/0.8969/0.9729 | — | 0.4416/1.415/1.558 | — | — |
| stable64-write_tx5-t4 | 0.7079/1.106/1.735 | 1.511/0.9167/0.5964 | 2.135/1.223/0.5204 | 2.622/1.14/0.665 | — | 1.571/1.153/0.8801 |

## Metrics adverse in all three repetitions

Zero-read-pair controls execute identical ordinary paths; variation there cannot be assigned to executing read_many. Adverse roles in real read-pair mixtures still constrain adoption.

- random64-mixed_ro5-t4 / write.p999_ns: 1.008/1.598/1.65
- random64-mixed_ro5-t4 / write_pair.p999_ns: 1.046/6.292/1.372
- stable4096-mixed_ro5-t4 / throughput: 0.9637/0.9748/0.9355
- stable4096-mixed_ro5-t4 / cpu_per_call: 1.036/1.051/1.085; CPU pair qualifications: [True, True, True]
- stable64-mixed_ro10-t1 / write_pair.p99_ns: 1.032/1.031/1.055
- stable64-mixed_ro10-t4 / throughput: 0.9784/0.8282/0.8606
- stable64-mixed_ro10-t4 / cpu_per_call: 1.061/1.152/1.225; CPU pair qualifications: [True, True, True]
- stable64-mixed_ro10-t4 / read.p95_ns: 1.077/1.021/1.021
- stable64-mixed_ro10-t4 / read.p99_ns: 1.022/1.015/1.018
- stable64-mixed_ro10-t4 / write.p95_ns: 1.075/1.002/1.022
- stable64-mixed_ro10-t4 / write.p99_ns: 1.039/1.016/1.033
- stable64-mixed_ro10-t4 / read_pair.p95_ns: 1.041/1.015/1.017
- stable64-mixed_ro10-t4 / write_pair.p95_ns: 1.058/1.032/1.08
- stable64-mixed_ro10-t4 / write_pair.p99_ns: 1.033/1.028/1.077
- stable64-mixed_ro5-t1 / read.p999_ns: 1.047/1.532/3.235
- stable64-mixed_ro5-t1 / write.p999_ns: 1.014/1.761/3.584
- stable64-mixed_ro5-t1 / read_pair.p999_ns: 1.02/3.326/22.43
- stable64-mixed_ro5-t1 / write_pair.p95_ns: 1.018/1.018/1.291
- stable64-mixed_ro5-t1 / write_pair.p99_ns: 1.044/1.092/1.275
- stable64-mixed_ro5-t1 / write_pair.p999_ns: 1.295/10.1/20.6
- stable64-mixed_ro5-t4 / write.p95_ns: 1.06/1.019/1.002
- stable64-ro50-t4 / read.p95_ns: 1.316/1.219/1.063
- stable64-ro50-t4 / read.p99_ns: 1.2/1.196/1.033
- stable64-ro50-t4 / write.p95_ns: 1.264/1.155/1.058
- stable64-ro50-t4 / write.p99_ns: 1.222/1.181/1.061
- stable64-ro50-t4 / write.p999_ns: 1.354/1.749/1.175
- stable64-ro50-t4 / read_pair.p95_ns: 1.348/1.202/1.07
- stable64-ro50-t4 / write_pair.p95_ns: 1.434/1.173/1.076
- stable64-ro50-t4 / write_pair.p99_ns: 1.279/1.161/1.108

## Trace and interpretation limits

Every formal mode/pass phase's worker digests were compared. Independent Python reconstruction covered 10 unique 1,000-call admission traces and 72 recorded worker-phase digests across 12 admissions. No four-million-call trace or engine work was replayed.

RandomState processes share input traces but not a hash seed or physical routing. Stable DefaultHasher results describe that explicit configuration. Complete histogram arithmetic does not remove shared-guest scheduling variation or establish sustained service latency. Recorded full-payload oracle success is separate from arbitrary-history linearizability.

Author summary/CSV repeat values, ranges, directions and CPU flags match the raw recomputation. The author's CPU summary ratios remain raw observations when a pair is unqualified and cannot establish a qualified CPU adoption claim.
