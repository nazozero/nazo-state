# Independent reproduction of F's read sentinels

F's small smoke used two pairs of release server processes, 65,536 commands per case and depth 32. Its Sync GET service CPU/op ratios were 1.135 and 1.160, throughput 0.892 and 0.842. Its single-key Sync EXISTS CPU ratios were 1.177 and 1.094, throughput 0.863 and 0.942. W1 holds the exact two F ELF identities and the same direct loopback driver and key templates. It raises the preregistered fixed-work capacity exposure to 262,144 per case, six independent pairs, then opens fresh services for a separate depth-1, 100,000-sample latency pass. Capsule C and L must keep their distinct timing boundary.

| Mode / request | Depth 32 rate | Depth 32 service CPU/op | Depth 32 client + service CPU/op | Depth 1 RTT P95 / P99 / P99.9 |
|---|---:|---:|---:|---:|
| Sync GET | 0.995 | 0.911 | 0.928 | 0.897 / 0.983 / 0.814 |
| Sync EXISTS one | 1.234 | 0.918 | 0.888 | 0.962 / 0.940 / 0.845 |
| Memory GET | 1.022 | 0.880 | 0.928 | 1.029 / 1.004 / **1.139** |
| Sync EXISTS two distinct | 1.087 | 0.944 | 1.049 | 1.054 / 0.988 / 1.039 |

All numbers are within-round ratios before summarizing. F's specific pair of adverse throughput/CPU medians on Sync GET and single-key EXISTS did not recur in W1. The new Memory GET single-request P99.9 ratios are 1.369, 1.147, 0.766, 1.439, 1.131 and 0.906. Its median 1.139 exceeds the 1.10 review threshold. The separate single-request Sync two-key EXISTS pass has a throughput ratio of 0.943, service CPU 1.050128 and client+server CPU 1.066. Individual exposure to the observer changes the claim: those are single-request, instrumented fixed-work costs. The CPU windows of all affected processes are retained. For the six Sync single-key EXISTS pairs the first 100,000-request per-arm P99.9 was 306.911 µs vs 4.070901 ms (13.264x); its six-pair median is 0.845. This outlying pair remains present in all summaries.

Minimal matching reproduction inputs, commands and binary digests are in PRE-REG.md and REPRODUCE.md. For Memory GET use the raw per-case rows from latency/r{1..6}-memory.jsonl and individual u64le.zlib traces whose filenames end in get1. For Sync EXISTS use latency/r{1..6}-sync.jsonl with case exists1 or two. Each individual trace contains all 100,000 serial send-to-checked-response ns values in wire order. Compute the rank 99,900 separately for each process, divide candidate by baseline within each round, then report all six ratios. The data record real loopback round trips. The available endpoint clocks do not identify a kernel, reactor, lock, core or storage cause.
