# Actual transaction clock-call counts

This is a finite invocation-count control, **not a performance measurement**.
No throughput, CPU/op, wall duration, latency percentile or profiling-time gain
was measured. A clock library call may use a vDSO; these counts must not be
described as counts of kernel syscalls.

## Sources and method

`prepare.py` extracts complete, unmodified `src/store.rs` modules from:

- Baseline `af3f425c13d345e168eddb91dec60ee53baee237`.
- Candidate `352140a095a9ea7e0bea85356b6a6bca3704480e`.

Their fixed SHA-256 identities are checked before generation and recorded in
`source-manifest.json`. Both modules compile into one Rust 1.100.0 / Edition 2024
executable with the exact hashbrown/parking_lot dependency versions. No engine
source is modified or instrumented.

The separate C `LD_PRELOAD` interposer forwards real `clock_gettime` calls to the
next implementation. It increments a thread-local integer only when counting is
enabled and the requested clock is `CLOCK_MONOTONIC`. Rust resolves its begin/end
functions via `dlsym`, enables counting immediately before a fixed API loop and
disables it immediately afterwards. Construction, population, each cell's 128
warmup calls, output and destruction happen with counting disabled. The caller
is single-threaded and uncontended. FFI/unsafe code is confined to this research
harness; production's unsafe prohibition and source are unchanged.

Before any API-loop conclusions, a real `Instant::now()` positive control must
produce exactly one intercepted call. An unavailable hook or bypassing platform
would report `not_observed`, rather than infer zero calls from an ineffective
instrument. This run reported **observed**, with positive control **1**.

## Observed result

The program was compiled and executed once. Each cell used **10,000 complete
`Store::transaction` API calls**, with verified callback contents/checksums.
No cells were repeated or selected after inspecting their counts.

| Cell | Baseline CLOCK_MONOTONIC calls | Candidate calls |
|---|---:|---:|
| Empty declaration, N=0 | 10,000 | 0 |
| Two missing keys | 10,000 | 0 |
| Two resident keys without TTL | 10,000 | 0 |
| Two resident keys with far-future TTL | 10,000 | 10,000 |

All eight API results and expected call counts matched. The two-TTL-key cell
demonstrates one common sample per transaction, rather than one sample per key,
for this actual execution. These counts confirm the intended removed calls;
they do not establish end-to-end performance adoption or all possible platform
behavior. The candidate's allowed common observation point moves later within
the guard-protected interval; real near-deadline schedules need not produce
identical answers at two different legal observation instants.

## Evidence and reproducibility

- `result.json`: complete positive control, all eight count/results rows and
  embedded source manifest.
- `receipt.json`: exact build/run commands, compiler versions, exit code,
  resolved ELF/interposer paths, byte sizes and file SHA-256 identities.
- `source-manifest.json`: original source and research harness identities.
- `Cargo.lock`, `prepare.py`, `src/main.rs`, `interpose.c`, `sources/*.rs`: caller
  and full source inputs. Captured build logs and empty run stderr are retained.

Rust executable SHA-256:
`cced7d5d553a06d84cdb9b3d8d83e11bbfb50c43ab5cd8b58214652fb7229dcb`.

Interposer SHA-256:
`e18b9041bc29a41af9ba5b40ac46a2fa6d9a64101fa67be78a261c764f0e951d`.

From this directory, with the installed Rust 1.100.0 toolchain/cache selected:

```sh
python prepare.py
cargo build --offline --release
cc -shared -fPIC -O2 -std=c11 -Wall -Wextra -Werror interpose.c \
  -o target/libnazo_clock_count.so -ldl
LD_PRELOAD="$PWD/target/libnazo_clock_count.so" \
  target/release/transaction-clock-count
```

This diagnostic must remain separate from the ordinary benchmark executable:
preloading a per-call counter deliberately changes execution cost. Its execution
time is not usable as a baseline/candidate performance comparison.
