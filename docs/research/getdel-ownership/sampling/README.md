# On-CPU software sampling of four GETDEL / DEL callers

Use the unmodified #71 interfaces ELF from build.sh, saved under the filename stock. The measured process compares the same inputs, checks returned bytes (GETDEL) or presence (DEL), and checks final state. The worker sample scope includes key generation, API, consumer and bookkeeping. It excludes preload, thread creation and the final whole-table audit.

The glibc interposer enables an independent PERF_COUNT_SW_TASK_CLOCK event with PERF_SAMPLE_IP on each worker at its first CLOCK_THREAD_CPUTIME_ID read. It disables it at the second read. In #71 these are immediately before and after the worker loop. The hook includes surrounding clock calls and work in the measured interval. Reading the ring occurs after disable. Each case is protected by the common timing lock. No rate or latency inference is made from profiled processes. RandomState still seeds per process. Only on-CPU user instruction pointers are sampled. A PC can be delivered after the instruction whose load or other operation delayed progress. These are neither hardware counters nor blocked-time measurements.

The 16 cases alternate the engine and operation order in four rounds. Periods are 100, 239, 131 and 191 microseconds of task time, applied equally to all four cells within a round. Compare fractions per round, since raw pooled counts give more weight to shorter periods. The global top-PC table also preserves raw pooled counts.

```sh
python3 run.py /path/to/build/stock /tmp/getdel-ip-raw
python3 analyze.py /tmp/getdel-ip-raw
sha256sum /path/to/build/stock /usr/lib/x86_64-linux-gnu/libc.so.6
addr2line -ifC -e /path/to/build/stock 0x6c1d5 0x10023f
```

The exact sampled ELF's Nazo PC 0x6c1d5 is in the full key equality check in Store::remove at src/store.rs:360, immediately after a bucket key word load at 0x6c1d1. Kevy's PC 0x10023f is in KevyMap::find_by_borrow at map_keyed.rs:325, immediately after loading the key's representation tag at 0x100239. The positions can be verified using objdump on the measured ELF. Both accesses occur while the respective shard write guard is held. Neither position identifies a hardware cache level, stall cause, nor a safe way to elide exact equality.

The free column counts IPs inside the exported libc free symbol and its direct internal callee at 0xa02e0..0xa0530. On the fixed glibc, the call from 0xa313b and the FDE boundaries identify the latter. Other callees or allocation-related instructions outside those ranges remain separate. Symbol ranges are guarded by libc identity for the unnamed callee. The ratio is a partial on-CPU location count, not a fraction of total allocator end-to-end time.

The stock ELF SHA-256 is 980728b25af9809954fcc45d3f6627b78bf6ba4c0ef6468d7992e00e8f5bbd0b and libc SHA-256 is cc7377e8816cefadbb4ee083f5387f67a4a883d90bc273160842a6ac075af662. Driver P95, P99 and P99.9 are measured without this hook.

| Engine | Operation | IPs | Bucket-key load plus next instruction, median [min,max] by round | free + direct helper share, median [min,max] |
|---|---|---:|---:|---:|
| nazo | getdel | 7,024 | 51.6% [48.1, 52.9] | 10.3% [9.1, 12.8] |
| nazo | delete | 8,947 | 46.0% [34.3, 55.0] | 14.9% [10.2, 24.8] |
| kevy | getdel | 16,939 | 31.4% [24.7, 70.7] | 7.4% [1.7, 11.2] |
| kevy | delete | 8,011 | 31.2% [27.2, 36.4] | 4.9% [4.3, 5.8] |

Each of the 16 cases completed 524,288 operations and passed final-state checks. All 64 worker rings completed with zero lost or unexpected records. In every round for both engines and both operations the highest individual PC fell in the respective two-instruction bucket-key window. Kevy GETDEL round four was anomalous with 2.236 s of summed task clock and 10,508 samples, versus 0.261–0.363 s in rounds one to three. The highest IP shifted from 0x10023f to the immediately preceding load at 0x100239. The cause of this outlier is undetermined. The medians above weight each round equally. This shared DEL/GETDEL signal does not isolate the source of the P99.9 difference.
