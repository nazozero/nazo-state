# 会话 H · #158 嵌入式与默认 TCP 交叉验收

## 第一版 H1 · 不建议直接整合

655，2026-12-12 UTC。主比较是嵌入式公开接口，同时检查同一核心的服务执行路径。A 负责最终集成。单人实施及复测，不授予独立第三方验收资格。

- base 为 main 6b95449d493b72690265a5ec23ec0c7dcad1bf8e。head 为 #158 493ae079bae68d83fcee81c67a25ab261b977554。efc426a2f78de50981b067a648032b088471257d 仅增加证据及清单。aa 再跑 head 原 ELF。
- ship 为 89c9e7401ce5d14e0730bbba92bda940a3871d57 与 bdcbc269649c5b28a4a87be5df1edbfb2575084b 的合体。未单独验收两个提交。测量树 f73d02cc81f9572e8046dd777c31ddaf2e66fca2，提交只补了 source-manifest。二者 src 都是 26e0e00cd3635ef51e025b67a19596384e0cf3a8，crates 和 Cargo.lock 与 head 相同。源码路径和 Git 元数据可影响二进制。实际文件以 [identity.jsonl](results/identity.jsonl) 为准。
- 共享写保护下决定是否需要访问记录及完整用量快照。固定长度更新不改变所有权。结构修改继续由 RAII 负责，命中可复用存储时仅补真实差量。未绕过可观测的 WATCH、访问策略、索引切换与过期。原生列表直接生成既有格式的有界补丁，单值弹出不再经一层集合。服务文件没有改动。

### 六轮中位数，单位百万次/秒

|入口与操作|main|PR|H1|
|---|---:|---:|---:|
|Native 64 B SET，1 调用者|40.79|14.70|37.49|
|Native 64 B SET，4 调用者|73.02|37.42|93.11|
|Native 64 B 80/20，4 调用者|101.02|74.45|106.16|
|Native 4 KiB SET，4 调用者|34.63|27.29|38.75|
|Native 64 B GETDEL 核验、析构并重新插入，4 调用者|28.89|9.66|12.25|
|ByteStore 64↔65 B，4 调用者|73.66|38.36|40.79|
|A 原驱动 Native 32 B SET|37.40|14.37|33.92|
|A 原驱动 MIX50|35.23|19.97|33.66|
|A 原驱动 NX 已存在|34.16|23.45|30.60|
|A 原驱动 HASH50|16.34|11.93|14.16|
|A 原驱动队列 8|12.19|8.23|10.15|
|A 原驱动队列 8192|0.098|8.32|10.49|
|A 原驱动 PUSH|1.88|2.72|3.93|
|TCP 16 连接 64 B SET P16|13.44|6.13|5.77|

以上 Native 行取服务默认构建依赖的 rlib。PR 比 main 多记全局 key 数、payload、实占与峰值等信息。H1 未消除变长和移出重新插入时的竞争。把统计简单分散到分片会使读取用量从常数变为扫描，还会改变并发读取结果。单独检查 usage，256 分片从约 0.8 到 61.4 ns，1024 分片约 594 ns，拒绝采用。关闭统计的对照只用于成本分解。

最重要的反例是默认 TCP SET。相对 head，H1 16 连接吞吐逐对中位 −6.0790%，CPU +6.5403%，6/6 轮不利。4 连接 SET 的 CPU +5.6198%。direct 4 调用者 8192 键/人 ByteStore GET 吞吐 −5.6331%。[独立计数](results/syscalls.jsonl) 102400 次 SET，两边都是 400 次 malloc/free、6400 次读、6400 次发和 6400 次 epoll，不能据此排除 CPU 代码差异。服务默认使用访问跟踪，经过 order::borrowed_update。汇编边界有变化，不能据此单独判定物理原因。保留该版本以复核反例。

### 数据及界限

- [逐轮全部记录](results/raw.csv) 与 [绝对中位数](results/medians.csv)、[配对变化](results/pairs.csv)。110 个可计时格，92 个有 main 比较，18 个 PR 新增命令入口无等价 main。2559 条含 27 条单独分配计数。seq 是各系列的原始顺序，r 为 0–5。表内 qps1–6 等为按轮相除再减 1 的百分数。qps_pct 为其逐对中位，区别于绝对中位数之比。5% 且 ≥5 轮不利且大于同轮 head A/A 绝对变化中位的两倍，只用于定位异常。配对中位与 A/A 都不能替代因果证据。
- 一次进程一个工作量。固定次数、相邻轮次反序、按种子打乱格次序。direct 是默认库，builtin 是默认 server 的实际依赖。共享同一实例，调用者键域独立。H 夹具 15 B 键，每人 256 或 8192 键。借用 GET 检查值，SET 交替内容，MGET 每次 4 键，take 含校验、析构、重插。TTL 为相同绝对期限的更新。A 夹具使用 f0afb579 原驱动，8 B 键，固定 64 键和 32 B 值。队列轮换计两次操作，PUSH 含清理。详见脚本和上游驱动。
- medians 中 qps 为工作量/秒，cpu、cli 为进程 CPU ns/次，TCP 分开记录服务与客户端；PSS、匿名 PSS、RSS 为计时结束后进程 KiB，包含驱动及已映射执行文件，并非引擎净占用。延迟单位 µs，H 取每个线程 64 笔整块分位的最大值，A 用原驱动批直方图，TCP 为整批。不要当作单请求尾延迟。原始 b*_ns 和 TCP p* 为 ns，A 原始 p* 为 µs。跟踪及分配实验不参加吞吐计时。
- [环境筛查](results/qualify.txt) 记录正式批次前后 /proc/self/schedstat 增量及 cgroup。原 CPU 组出现显著排队，H1 首个正式计时前统一切到 168/170/172/174，客户端独立。cross-test 与 preflight 仅为环境和工作量控制。共享机器，未取得独占核或可归因 PMU 资格。samples*.jsonl 是单独诊断的 SIGPROF 样本。不能推断到 NUMA 或硬件计数器事件。
- [探索记录](results/screen.csv) 保留早期筛选、失败方案和不同工作量。initial/ablate 检查未启用访问追踪时仍计算 find 的代价，controls.py 中 nouse/both 故意破坏用量合同，change 中 nopayload/nocounters 也仅为诊断。usage 中 split 为拒绝的分片计数。[正确性收据](results/ship-checks.txt) 及 [线上协议控制](results/wire.jsonl) 覆盖 OOM 拒绝、LFU、WATCH 失效及并发修改策略后的键数和 payload 收敛。全 workspace 全特性 863 通过，11 忽略，另有 A 的 12 项交错控制。原生 perf 面板只覆盖 Memory，未更改 WAL、ACK 或默认哈希。
- 正式批次前检查了完整工作量、返回值与终态。所有有利和不利的计时行均保留。测试使用的 CPU 是可用逻辑处理器，不能用绝对速率推算生产 SLO。

### 复现

Linux x86_64、Rust 1.100.0、Python 3.11、glibc、binutils。需要包含上述 Git 对象及 18ac31ce、9079f4e9、f0afb579、b0ed86ca 的本地仓库。重建有独立的 ELF 身份。原始 trace 探针沿用早先 H 的 glibc 计数器。只想复核结果可直接运行前两条。

```bash
d=research/pr158-session-h-embedded
(cd "$d" && sha256sum -c SHA256SUMS)
python3 -B "$d/summarize.py" view "$d/results"
repo=$(git rev-parse --show-toplevel)
bash "$d/replay.sh" "$repo" /tmp/158-h1-clean bdcbc269649c5b28a4a87be5df1edbfb2575084b
(cd /tmp/158-h1-clean/emb && bash guard-check.sh "$repo")
cd /tmp/158-h1-clean/emb/ship
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features -- --test-threads=6
```
