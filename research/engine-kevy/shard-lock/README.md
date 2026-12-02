# 同一 ELF 更换分片读写锁

用 63c27c6d 的完整 Memory 核心与同源副本替换分片锁。副本采用 std::sync::RwLock，遇已经 poison 的锁取回 guard，保留先前的回调 panic 合同。持久提交队列的锁独立。进程启动时选择引擎，热路径为各自单态化公开 API。第三臂是同一二进制的官方 Kevy。288 个独立进程、8 个工作负载、6 种平衡顺序、两种独立观察方式，与完整组合使用相同工作量和 oracle。

| std／原锁 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | P99.9 |
|---|---:|---:|---:|---:|---:|---:|---:|
| changing_write-4-4096-65536 | 1.016 | 1.003 | 1.000 | 1.000 | 0.951 | 0.754 | 0.854 |
| miss-4-64-65536 | 0.974 | 1.029 | 1.003 | 1.002 | 0.995 | 0.997 | 1.033 |
| mixed20-4-64-65536 | 1.031 | 0.977 | 1.001 | 1.000 | 1.012 | 1.017 | 1.007 |
| mixed50-4-64-8192 | 0.996 | 1.004 | 1.004 | 1.011 | 1.003 | 1.011 | 1.003 |
| read-1-64-65536 | 1.012 | 0.989 | 1.004 | 1.004 | 0.985 | 0.998 | 1.035 |
| read-4-64-65536 | 1.078 | 0.968 | 1.001 | 1.002 | 1.006 | 1.017 | 0.997 |
| read-4-64-8192 | 1.005 | 0.999 | 1.008 | 1.010 | 0.995 | 1.008 | 1.052 |
| tx2-4-64-8192 | 1.027 | 1.005 | 0.997 | 1.002 | 1.007 | 0.964 | 0.913 |

65,536 键四调用者普通读，吞吐及 CPU 各有 4/6 轮改善，P99 仅 3/6；8,192 键时吞吐接近，P99.9 回退。采取同种标准库锁后，65,536 键四调用者相对 Kevy 的 CPU/op 仍为 1.323 倍。保留 parking_lot。该试验包含锁的实现及布局差异，尚不能把时差拆成 RMW、缓存或调度的单项成本。实际 ELF 与全部轮次请见 plan.json.gz、rounds.jsonl.gz、paired.csv。

在父级说明的 /eng/final1 输入上复跑，实验比较用环境变量仅在计时前选择一次。

~~~sh
python3 prepare.py /eng/final1 /eng/lockstudy
cd /eng/lockstudy/bench
CARGO_TARGET_DIR=/eng/lockstudy/target cargo +1.100.0 build --release --offline --bin acceptance-closed
CARGO_TARGET_DIR=/eng/lockstudy/target cargo +1.100.0 build --release --offline --locked --bin acceptance-closed
cp /eng/lockstudy/target/release/acceptance-closed /eng/lock-accept
python3 /path/to/research/engine-kevy/shard-lock/panel.py /eng /tmp/new-lock-runs
~~~
