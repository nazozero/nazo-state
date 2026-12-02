# 删除计数是否需要时钟

63c27c6d 的 remove_many_owned 在所有非空批次读取一次单调时钟。8b314be9 将观测时刻移至首个带期限的实际记录，仍持有所有业务锁；后续有限期限共用同一次观测。两端均回滚提交或比较错误，析构时机、输入上限、去重和 WAL 字节沿用原实现。LD_PRELOAD 实数计数在 1、2、8、64 键共 24 种缺失、永久、有限、过期和混合场景核查了返回值和最终状态。非空的纯永久/全缺批次由一次 CLOCK_MONOTONIC 降为零；有限记录始终恰好一次，空批次为零。[原调用次数](final1.csv) · [候选调用次数](delclock.csv)

| 四组定向结果，候选 / 63c27c6d | 吞吐 | CPU/op | P99.9 |
|---|---:|---:|---:|
| Intel，双键永久 | 1.242 | 0.804 | 0.864 |
| EPYC，双键永久 | 1.226 | 0.814 | 0.867 |
| Intel，双键全部有限 | 0.963 | 1.037 | 1.026 |
| EPYC，双键全部有限 | 0.950 | 1.052 | 1.000 |

每组用 131,072 次操作，非逐笔计时与全量计时独立，旧动态、新动态和同 ELF 静态六种排列。两个环境每个各 216 个进程；Intel 初筛 72 个进程分列。每隔 8 键设置有限期限，双键 CPU/op 比为 0.839/0.857。64 键的收益和退化更小。另一种 74751ed3 先完整收集记录，在锁内定位首个有限期限后再计算计数。EPYC 四对中双键永久吞吐 1.222、CPU/op 0.776；双键全部有限时 P99.9 1.176。两个候选均保留定向研究身份，默认版本沿用原始观测时刻。[Intel 六轮](confirm/paired.csv) · [EPYC 六轮](../epyc/delete/paired.csv) · [后置计数补丁](staged.patch)。

复跑用 ./lazy.patch 或 ./staged.patch 应用于 63c27c6d 的副本。用上级 build_route.py 和 720036c5 的 docs/convergence/21102/evidence/memory/native.rs 构建原版 final1 与新实现 delclock。执行 `bash build-proof.sh /path/to/arms /path/to/native.rs /tmp/new-proof`，再以 confirm.py 运行平衡面板。中国新容器上用 ../epyc/run-clock.sh，它按实际 affinity 生成观察器，实际命令保存在 plan.json。后置计数的四对仅检验无期限/全有限的 2、64 键。
