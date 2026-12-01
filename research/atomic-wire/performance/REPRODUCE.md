# 21002/21003 定向验证复现

试验窗口为真实 TCP loopback。独立重启每个进程；同一实验组不更换客户端 ELF。Nazo 原生默认安全哈希、Rust 1.100.0、Edition 2024。Redis 8.12.0 和 Valkey 9.2.1 按冻结官方 commit 构建，保留默认 jemalloc。Memory 关闭 AOF 和快照、服务端单 I/O 线程。客户端与服务共享 guest CPU 4–8，不声称独占物理核。所有构建结束后才开始计时。

## 限定面板

| 内容 | 独立比较 | 每轮有效工作 | 进程数 |
| --- | --- | --- | ---: |
| MSET 2×64 B | 候选、Redis、Valkey | 4 条连接共 100,000 次已有值覆盖 | 30 |
| DEL 2×64 B | 同上 | 4 条连接共 100,000 次成功的两键删除 | 30 |
| 普通路径 GET、覆盖 SET、EXISTS、GET Pipeline32、MGET2、单键 DEL | 候选、实际直接父提交 | 非 Pipeline 每进程至少 100,000 条请求，Pipeline 每进程 100,000 批 | 144 |
| 累计 Memory GET64 | 候选、ce961375 | 单连接每进程 114,688 条请求 | 24 |

普通与累计六对，新增命令每项每个竞品五对。对照顺序预先平衡，吞吐和全量计时同固定工作量但使用新进程。吞吐、CPU、RSS/PSS 取非逐笔计时组；延迟取独立全量计时组。累计容量和 CPU 另列全量计时结果，检验观察方式与历史判决的关系。P95、P99、P99.9 每个角色每进程至少 100,000 样本。Pipeline 按整批延迟。普通与累计警戒线沿用吞吐最低 0.95×、CPU 和内存最高 1.05×、三个尾部最高 1.10×，逐轮保留同向与反向结果。

MSET 每次交替改写同一归属调用者的两个 64 B 值；结果逐条检查 `+OK`，最终核对全量二进制值和版本。两类 DEL 都使用不重叠目标。热身与测量的键全部在启动后预填，热身删除和测量删除键不重叠，目标从未复填。最终用 GET 校验所有目标均为 nil。两键 DEL 每条必须返回 2。该负载衡量有界、递减的已预填键域，不外推到稳态反复重插。初始化、复查和关闭计入单列的全生命周期 CPU，计时组和无逐笔计时组均单列这些阶段。CPU/op 是客户端加服务 CPU；RSS/PSS 定期采样时对客户端与服务求和。延迟包含客户端编码、TCP、解码和逐条结果校验。

## 准备和执行

从 [20901 固定工具快照](https://github.com/nazozero/nazo-state/tree/9725175a4801e068e0dda012d093092887984478/research/multi-kv/performance) 复用 `patch_harness.py`、`patch_fixed.py`、`patch_mget.py`、`memory_panel.py` 与其准备说明。准备 `/work/repo` 的 ce961375 验收源码和 `/work/multi81` 的官方构建、参考收据、MGET 驱动源码与 ELF。普通命令使用 `/work/build-harness/release/acceptance-closed`。将四个完整 Git archive 命名为 `baseline.tar`（5dbc22cd 阴性控制）、`parent.tar`（实际直接父）、`candidate.tar`、`cumulative_baseline.tar`（ce961375），与本目录脚本一同复制到测试容器 `/work/atomic82`。主机端确认 `git rev-parse <候选>^` 等于实际直接父。将 [fc14d56a 的服务启动助手](https://github.com/nazozero/nazo-state/blob/fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746/research/75-service/server_harness.py) 解到 `/work/legacy/research/75-service/server_harness.py`。

~~~sh
cd /work/atomic82
CANDIDATE_SHA=726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63
PARENT_SHA=c0e4b1f21f1eb214c9b0a956e886fdca0f468d61
mkdir -p out harness
sh build_services.sh baseline parent candidate cumulative_baseline
cp -a /work/multi81/harness/. harness/
(cd harness && python3 ../patch_atomic_client.py &&
  CARGO_TARGET_DIR=/work/atomic82/build-client cargo +1.100.0 build --locked -j 4 --release \
  --bin acceptance-closed --manifest-path acceptance/Cargo.toml)
sh pilot.sh
gcc -shared -O2 -Wall -Wextra -Werror -fPIC -o sync_count.so sync_count.c
taskset -c 9 python3 fixtures.py baseline redis valkey candidate > out/preflight.jsonl
taskset -c 9 python3 probe_sync.py --upstream-only > out/sync-upstream-preflight.jsonl
export PYTHONPATH=/work/repo/acceptance
taskset -c 4-9 python3 run.py --candidate-sha "$CANDIDATE_SHA" --parent-sha "$PARENT_SHA"
python3 summarize.py --complete
taskset -c 9 python3 probe_sync.py > out/sync-rounds.jsonl
python3 summarize_sync.py
~~~

`run.py` 在执行前以独占创建方式写入固定计划。每轮留实际客户端和服务器 ELF、原始输出与错误输出哈希。审计重新校验归属、直方图、工作量、错误计数和全键 oracle；原始 HDR 和完整日志保留在容器。使用新结果目录复验，不覆盖已有轮。

同步探针独立于性能面板，不计延迟。单连接逐命令等待 ACK，启动和预填后开始、闭合最后 ACK 后结束。切换两键一条命令和两条串行单键命令时，保持各 32 个实际变更键。每臂三轮，进程关闭和重开后重新读回。Redis 和 Valkey 实际回读 AOF `always` 且禁用 rewrite；Nazo 启用 Sync。动态插桩分别计数库接口进入的 `fdatasync` 与 `fsync`，包装直接发出对应真实系统调用并记录错误返回。结果只说明所测 ACK 窗口的同步调用数。不同引擎的持久发布顺序与失败合同保留各自定义，串行命令也有独立提交边界。重开只验证 SIGTERM 停止进程后的恢复结果。宿主是 WSL2 overlayfs。



