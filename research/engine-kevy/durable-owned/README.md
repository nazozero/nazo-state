# 强同步动态双键复验

同一初始库，基线 726dd6b3、组合 63c27c6d。复用 #85 的两个公开操作及同 ELF 静态对照。六种排列，36 个独立进程共 73,728 次成功提交。每个进程逐项验证 4,096 个键、关闭再打开重复验证。每个负载的 18 份 WAL 各自具有相同的 SHA-256 和 2,049 个校验有效帧。guest ext4 为 Docker 命名卷，相同挂载及 CPU 20。

| 组合动态／参照 | 工作 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | 分配/op |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| old-dynamic | replace | 0.997 | 0.988 | 0.997 | 1.010 | 1.003 | 1.123 | 0.500 |
| new-static | replace | 1.034 | 0.971 | 1.004 | 1.015 | 0.966 | 0.903 | 1.000 |
| old-dynamic | remove | 0.998 | 1.043 | 1.006 | 1.016 | 1.006 | 1.006 | 0.714 |
| new-static | remove | 0.998 | 0.999 | 1.013 | 1.015 | 1.002 | 1.043 | 1.000 |

每进程 2,048 个独立提交，不符合 P99.9 正式样本门。CPU 包括时钟及调用者，内存为进程快照。新动态的覆盖 P99 1.123 倍，仍有不利结果。磁盘完整起停、计时后验证与静态参照均沿用原方法。

从 720036c5 的 docs/convergence/21102/evidence/sync 取 pairs.py、sync_cost.rs、transitions.py 和 count_sync.c。将 pairs.py 中 OLD 的源身份改为 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63，其余原样使用。分别在两个干净输入的 examples/ 放入 sync_cost.rs，执行 cargo +1.100.0 build --release --locked -p nazo-state --features persistence --example sync_cost。真实 ELF 和 ext4 挂载见 plan.json。

~~~sh
python3 pairs.py run /tmp/new-sync --old /obs/base-sync85 --new /obs/final1-sync85 --candidate 63c27c6d0ec4bc9d240355889f85066121b46ede --ext4 /data --cpu 20
python3 pairs.py verify /tmp/new-sync
python3 transitions.py /obs/final1-sync85 /data /tmp/new-transitions.json
~~~

逐进程汇总及原样本摘要在 rounds.jsonl；summary.json 保留六个配对比值、两臂绝对中位数和分配计数。
