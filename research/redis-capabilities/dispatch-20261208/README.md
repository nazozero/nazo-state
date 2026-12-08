# Isolating the session control path

Control is `88a1e322d7a01e762a956d109cdf10eee987bbd4` from PR #158. The variant changes only the `main.rs` and `session.rs` command route: canonical uppercase GET, SET, MGET and MSET bypass transaction, subscription and blocked-command dispatch when the connection is outside MULTI and has no subscription. Both variants still use the same namespace, native execution and durable batch paths. The source change is in the enclosing commit; test and evidence files do not affect either release binary.

- Same cloud Xeon Platinum 8573C instance, Rust 1.100.0, `cargo build --release -p nazo-state-server --all-features --locked`. The server inherited vCPU 0–3, the driver 4–7.
- Four closed-loop TCP clients, private hot sets of 1,024 keys each, 64-byte values, 16 commands per batch. 0.5 s warm-up after prefill, 2.0 s measured. Each response is verified byte-for-byte.
- Six randomized A1/A2/B triplets per cell (72 runs). A1 and A2 use the same control build. Per block B is compared to the geometric mean of A1/A2; report the median of these ratios. CPU is service-process user and kernel time from Linux procfs. Latency is batch RTT, not per-command or open-loop latency.

| Scenario | Throughput change | Server CPU/op change | Batch P99 change |
|---|---:|---:|---:|
| Memory GET | +3.3% | −4.3% | −4.1% |
| Memory SET | +0.8% | −1.3% | +2.2% |
| Memory 80% GET, 20% SET | +2.3% | −5.5% | −2.8% |
| Write-group 80% GET, 20% SET | −0.3% | −0.4% | −2.7% |

GET throughput rose in 5/6 blocks; mixed Memory server CPU/op fell in 6/6. SET and Write-group throughput are inconclusive. One GET P99.9 ratio was 2.14×, despite a paired median of +4.4%; the screen does not establish an upper-tail non-regression. This compares one PR revision with the same revision plus the route change, not main or other systems. No conclusion about the earlier Write-group slowdown versus main.

Binary SHA-256, control: `d79a6bccc8e64f2be56e8e6d686c54b1da2ac65a84b1e5015271920b78ace278`; variant: `fc731eb14dec469c0d921d5ab2228fe9cb282b5f090f9dd37f6e3d8e887247d5`.

To repeat on Linux with at least eight available vCPUs, build the control and the production source of the enclosing commit into separate release executables, then run:

```sh
cc -O3 -std=c17 -Wall -Wextra -Werror -pthread load.c -o /tmp/nazo-dispatch-driver
python3 run.py /path/to/control /path/to/variant /tmp/nazo-dispatch-driver /tmp/nazo-dispatch-rerun
```
