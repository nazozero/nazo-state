# 21101 服务内存生命周期复现

继承 [#82 的固定程序和实验工具](https://github.com/nazozero/nazo-state/tree/8529bbace6ad1b7e3a16c861f1477c2ae316d866/research/atomic-wire/performance)。Nazo 是 `726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63`，Redis 是 `215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2`，Valkey 是 `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef`。保留 #82 三个实际服务 ELF，启动参数从冻结的 `del2_64` 计划逐行取得。运行脚本验证原计划、原客户端、冻结服务 ELF 哈希。新的研究客户端和原客户端各有独立的 ELF 身份。

在原 WSL2 Docker 镜像与 CPU 掩码 4–9 中运行。Rust 1.100.0、Edition 2024，保留官方 jemalloc 构建、AOF 关闭和一个服务 I/O 线程。客户端与服务共享 guest CPU 4–8，结果汇总指定 CPU 9。需要准备原 `/work/atomic82/harness`、`/work/atomic82/out/plan.json`、`/work/atomic82/out/rounds.jsonl`、实际 #82 客户端及三个服务 ELF。原始 #82 本地与 GitHub 复现说明对应同一组命令。新运行必须使用空结果目录。保留未通过收据。

~~~sh
mkdir -p /work/del83/harness /work/del83/out
# Copy lifecycle.rs, patch.py, run.py and summarize.py to /work/del83
cd /work/del83
cp -a /work/atomic82/harness/. harness/
cp lifecycle.rs harness/acceptance/closed/
(
  cd harness
  python3 ../patch.py
  CARGO_TARGET_DIR=/work/del83/build cargo +1.100.0 build --locked --release -j 4 \
    --bin acceptance-closed --manifest-path acceptance/Cargo.toml
)
taskset -c 4-9 python3 run.py > out/progress.log
taskset -c 9 python3 summarize.py --complete
~~~

## 状态和观察器口径

208,192 个 16 B 键和 64 B 值使用 #82 的同一生成器和种子。预填完全沿用原来最多 256 条 SET 的 Pipeline。热身 4,096 组，删除 8,192 键。测量含两个 50,000 组阶段，共 100,000 组、200,000 键。两段共享四条负载连接，每个调用者负责固定的、不重叠的目标。每次 DEL 都必须回 2。删除和复填分别逐键全读核验一次，各覆盖 208,192 个键。Nazo 快照键数依据已确认操作和边界样本，Redis/Valkey 额外核对 DBSIZE 与 MEMORY STATS。每个快照先读取两个进程的资源，再用管理连接核对边界，避免把该次管理命令本身算进这次快照。删除末、1 s、12 s 分别采样，12 s 后才做全空逐键核验。随后把完全相同的键值重新插入同一服务实例。最后向每个服务发 SIGTERM 并验证进程退出。

阶段快照取匹配状态的当前 RSS/PSS，配对分母是同轮同阶段参照，取样跨度和时间戳均记录。VmHWM 是各进程的整个寿命高水位。阶段客户端省略原吞吐算法的直方图和逐阶段完整 delta 数组，阶段内三臂使用同一客户端，因而其绝对值与 #82 吞吐客户端绝对值分开。服务进程 CPU 按 /proc ticks 累计和分段增量记录。停止并回收后的服务进程 CPU 独立通过子进程资源统计读取。Redis/Valkey `INFO MEMORY` 的 allocator 指标来自各自 cron 缓存，状态切换后可能滞后；`MEMORY STATS` 的 live 键数、字典开销与 rehash 指标分别记录。两个来源均保留原定义。

单独观察器配对沿用 #82 没有中点停顿的吞吐流程。轻版只读原有窗口端点的统计，重版恢复 100 ms 周期采样并记录采样线程的 CPU 和 wall 成本。两版使用同一 ELF、服务器、负载和边界快照，仅改变轮询。窗口峰值按各自样本取最大值，轻版的端点峰不能替代重版的采样峰；判断观察器对内存差异的影响时对比相同端点。原 #82 峰值只在同口径重新列出，不拿峰值相减解释物理原因。
