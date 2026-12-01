# 原生阶段性验收复现

源码只使用 ce9613752e4dcde5eaca050302e612e53300a7e2 和 af3f425c13d345e168eddb91dec60ee53baee237。ce961375 的生产参照不变。两提交自带的验收驱动、版本表、验收门槛和 acceptance/Cargo.lock 完全一致。两份源码均 detached、干净，source-manifest 检查分别通过 130/107 文件。官方 Kevy Embedded 7.0.0 的 crate 校验和、解包源码、锁定特性由未修改的 accept.py build 核对。候选与 Kevy 使用同一个验收 ELF，af3f425 使用同驱动另编。两构建均 Rust 1.100.0、Edition 2024、锁定依赖、release、thin LTO、codegen-units=1。

CNB RTE 使用 182、184、186、188、183 的相同进程 CPU allowlist。前四个编号属于四个可见 core ID，辅助 CPU 183 与 182 是 SMT 同胞。官方闭环继承该 allowlist，#71 延伸线程分别固定在前四个 CPU。两者不合并汇总。CPU 容器配额 8 核，宿主独占及隐藏祖先未知。在计划所用 overlay 上验证了配置强同步、成功写和干净重开，不据此宣布 ACK-crash、故障发布或掉电合同等价。按现有 /tmp/nazo-state-round5-timing.lock 串行每个完整进程；同机其他任务请遵循同一把锁。

需要 Linux x86_64、Python 3.12、GCC/binutils 及已安装的 Rust 1.100.0。将 stage_native.py、collect_native.py、run_if.sh、stage_if.py 和 if-input 放在 /workspace/nazo-stage83-native。在其他环境复制实验须调整这些脚本中的绝对路径及 allowlist，并重新冻结计划。

~~~sh
set -eu
d=/workspace/nazo-stage83-native
mkdir -p "$d/active"
cd "$d/active"
git init -q
git fetch --depth=1 https://github.com/nazozero/nazo-state.git ce9613752e4dcde5eaca050302e612e53300a7e2 af3f425c13d345e168eddb91dec60ee53baee237
git checkout --detach ce9613752e4dcde5eaca050302e612e53300a7e2
git worktree add --detach "$d/baseline" af3f425c13d345e168eddb91dec60ee53baee237
export CARGO_HOME="$d/cargo" RUSTUP_HOME="$d/rustup"
export PATH="$CARGO_HOME/bin:$PATH" CARGO_BUILD_JOBS=4
rustc +1.100.0 -vV
git status --porcelain
python3 tools/source_manifest.py check
python3 acceptance/accept.py build --target-dir "$d/build-active"
cd "$d/baseline"
git status --porcelain
python3 tools/source_manifest.py check
python3 acceptance/accept.py build --offline --target-dir "$d/build-base"
cd "$d"
findmnt -T "$d" -n -o TARGET,SOURCE,FSTYPE,OPTIONS > fs-native.txt
df -T "$d" >> fs-native.txt
python3 stage_native.py freeze "$d/native-stage83"
sha256sum "$d/native-stage83/plan.json"
python3 stage_native.py run "$d/native-stage83" > run-native.jsonl
python3 stage_native.py summarize "$d/native-stage83" --output "$d/native-summary.json"
python3 collect_native.py
bash run_if.sh
~~~

闭环预登记是 14 个内存单元、2 个持久写单元，按同单元同轮配对。每轮三臂轮换，吞吐与逐笔计时独立进程，五个独立重复。内存默认 65,536 键、256 分片，1.0 秒测量和 0.25 秒预热。持久组 1,024 键，吞吐时长与内存组相同，逐笔延迟组为 2.5 秒。采用短窗口阶段性方案，区别于 U 的默认长窗口。成功得分之前先复算样本、HDR、CPU 算式、全部键验证及持久重开验证。报告接受工具中 P99.9 的每角色/窗口样本门槛 100,000，禁止从另一个 pass 借样本。所有未达门槛的 P99.9 留空。三个臂每次计算配对比，再按中位数与范围汇总。未经正式硬件资格和独立验收，不发全局性能、服务 SLO 或生产结论。

原生闭环 P95/P99/P99.9 是验收适配器及公开 API 调用的 wall 时间，包含同步析构及调度，完整计时介入可能改变性能。吞吐和 CPU/op 采用独立无逐笔计时 pass。活跃测量的 RSS/PSS 是测量前后及间隔约 100ms 的完整原生进程采样峰值，含数据、生成器、worker 与计时器状态。原始投影另列进程启动、预填充、测量端点及峰值。未测量真实 TCP、客户端 FIFO 或独立生成排队。官方驱动只提供预热与测量的进程 CPU，未记录通过终态校验和退出为止的全生命周期 CPU。生命周期墙钟仅记录外部验收窗口。

#71 补充复用原发布的 iface.rs、adapter.rs、wire.rs，文件摘要按 #71 公布值验证。不修改两份生产源码，仅在 disposable archive 的验收 crate 中登记额外 binary。新计划复用原脚本公开 API 语义及验证器，对照插入、删除、GETDEL、单键 EXISTS、整数更新、TTL SET、续期、四键借用读取。64B，指定 1/4 调用者，固定 524,288 或 1,310,720 次操作，独立无计时及采样 pass，每个尾部进程 131,072 或 163,840 样本。内存短测，TTL 均远离失效。原生 i64 和 Kevy 的字节整数操作有类型及解析成本差异。四键读取是无并发写的借用读取对照，静态或动态原子快照另计。GETDEL 返回实值，DELETE 对照仅检查存在并删除。补充额外保留适配器/API wall 与含几项生成操作的请求 wall，以及 Linux child rusage 的完整进程 CPU。

外部根索引与逐轮表保留 SHA-256 和紧凑投影。原始 HDR、stderr、全部尝试与环境收据保留在容器的 native-stage83/runs、interfaces/runs 下。没有传输可执行文件或原始日志集合。结论仅适用于上述可复现的固定工作量或固定窗口。


事务的单分片强对照使用同一验收 ELF、数据集、线程数和参照。两引擎同时切换至单分片，让 Kevy 使用官方 atomic()，保留原默认分片 atomic_all_shards 的结果。该面板在另一个计划内完成，结果不可与默认分片直接配对。

~~~sh
python3 stage_tune1.py freeze
python3 stage_tune1.py run > run-tune1.jsonl
python3 stage_tune1.py summarize --output native-tuning.json
~~~

获取某一问题单元的实际执行命令，可在计划中按工作负载、并行度、pass 或行 ID 查找。例如下列命令列出单调用者命中读取延迟的五组实际命令。复跑时须换新目录，在新计划保留与原行相同的 CPU、键、构建摘要与轮次顺序。

~~~sh
python3 - <<'PY'
import json
import shlex
from pathlib import Path
plan=json.loads(Path("native-stage83/plan.json").read_text())
for r in plan["rows"]:
    if (r["work"],r["workers"],r["pass_name"])==("read",1,"latency"):
        print(r["id"], shlex.join(r["argv"]))
PY
~~~

