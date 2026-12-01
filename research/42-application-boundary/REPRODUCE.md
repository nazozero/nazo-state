# 复现和结果字段

在包含本研究目录的 Git checkout 中使用 bash、Python 3 标准库、glibc、工具链 Rust 1.100.0。实验构建使用基线 acceptance/Cargo.lock、Edition 2024、ThinLTO、codegen-units=1、release debug=2，Kevy Embedded 7.0.0 的 core 和 persist 特性。只有 trace/replay_prefix.py 的离线输入统计额外使用 NumPy。运行时内存模式不上持久化设备。

```sh
study="$PWD/research/42-application-boundary"
build=/tmp/nazo42-app-build
bash "$study/build.sh" "$build"
elf="$build/target/release/app42"
python3 "$study/environment.py" "$elf"
python3 "$study/run.py" "$elf" /tmp/app42-rounds.csv
python3 "$study/run.py" "$elf" /tmp/app42-holdout.csv --families dispatch,history --rounds 4 --seed-base 0x501c1820 --workers 0,6,7,8 --aux 1
python3 "$study/history/reconcile.py"
python3 "$study/summarize.py" "$study/results/rounds.csv" "$study/results/holdout.csv" "$study/results/previous.csv" > /tmp/f42-paired.csv
cmp /tmp/f42-paired.csv "$study/results/paired.csv"
(cd "$study" && sha256sum -c SHA256SUMS)
```

构建目录和运行输出文件应为新路径。默认 worker 2,3,4,5、协调核 0，只表示本机分配；复验时通过 --workers 和 --aux 传入当地可用 CPU 并记入收据。各个进程获取同一个 /tmp/nazo-state-round5-timing.lock。代码、锁文件与运行时特性固定。完整调试 ELF 会编码构建路径；异地重建记录实际 SHA，再用同 ELF 内的配对得数。[独立历史补充实验](previous/README.md) · [完整应用源码](harness/main.rs)

| 结果字段 | 实际含义 |
|---|---|
| operations / wall_ns | 固定完成数除以起跑至最晚调用者完成的墙钟。吞吐运行无逐笔时钟。总数＝四个线程数之和 |
| cpu_ns / operations、worker_cpu_ns / operations | 起跑至控制器收到最后结果的进程 CPU，以及测量环路四个工作线程 CPU 之和。包含应用生成、校验、返回值处理；逐线程 CPU、起步偏移、切换、轻缺页另存。单个 API 的 CPU 没有被独立量到 |
| warm_cpu、warm_wall、warm_gate | 逐线程预读成本，以及控制线程通过开始栅栏后到所有线程就绪的墙钟。开始栅栏唤醒有偏移 |
| case_cpu_ns / case_wall_ns | 构造、预载、预读、请求、全表终态校验及表析构。排除进程启动、结果输出及剩余驱动局部对象的退出清理。该数值用于检查是否将工作搬出测量窗口 |
| api / request P95、P99、P99.9 | 各自测得的时长。前者从适配器入口前开始，含该适配器与响应校验；后者额外包括生成键和值。记账、直方图更新和末尾计数有另一个边界。尾部面板逐笔采样，每格 131,072 笔、直方图样本及分位均在投影到 CSV 前核验。无采样格留空 |
| rss_kib / pss_kib | 当前应用进程的测量端点和每 100 ms 的轮询最大观测值。短阶段主要是端点；双表组同时驻留两张表 |
| mapping / seed | Nazo 在同进程条件间克隆一份新建的默认 RandomState 并记录 1,024 键哈希指纹。独立进程重新取盐。Kevy 保留官方映射。请求流由种子和每线程编号决定 |
| position / rep / arena | 进程内条件顺序、配对轮次和进程启动时传给 glibc 的 arena 配置。arena 诊断的独立进程拥有各自盐、布局和分配状态。它改变分配器策略，未计量某一次 malloc 的固有时间 |
| checked_calls / oracle_keys | 所有调用在适配器内做返回校验；回合结束逐键比较完整值与独立重建的版本。预热调用均只读，mixed 所有写都走完整替换与即时析构 |

四调用者、16 B 键、64 B 动态值、256 分片、无期限。每轮独立建表，控制线程顺序预读前 8,192 键。控制器固定在辅助核。通用和单键臂共享请求生成、值分配的调用方合同、应用校验和底层公开接口。单键臂移除适配器的多路分派；外围仍有通用生成器，不是专门手写的最短基准。

实验环境为同一 EPYC 9V74 虚拟来宾。硬件 cycles、instructions、cache-misses 打开均返回 ENOENT，可打开软件 task-clock，调度事件和 cgroup cpu.stat 在本环境不可读。没有物理核/缓存或宿主抢占资格。完整结果包含所有正式轮次。留出启动时工作核与主面板有一个重合，发现后中止该配置，55 条准备记录不在正式结果里；按互不重叠的 worker 重新启动了完整四轮，未按表现选择结果。[环境收据](results/environment.json) · [留出复核](HOLDOUT.md)

从本轮冻结的 Git 树重新执行 build.sh，另一个绝对目录下的普通 ELF 为 `14ff0b2388ab5e3f88813f5ecba7fb1b3bf267931f8798e4b588dec0df44fc74`，与测量 ELF 不同。两者 .text SHA-256 分别为 `4b4927d9bc969bb75188c92b2b85bfc6d5a7290ea708179f6f41ea2c010ec554`、`9e793f12f957a2275087694fda5ef320fd4bf517a7d4ee37c4c18cbb844430cd`。重建中的 apply、single 符号大小与原版相同，两条件 Nazo 烟测均通过全部终态。另从同一重建树应用 previous.patch，与实际测量源文件逐字节核对，再次构建并在 Kevy 运行两个独立历史条件，烟测均通过。这里固定可重建的源码和可复算的数据，不声称跨目录二进制可逐位复现。
