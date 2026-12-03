# 流式字节恢复候选的独立审查入口

建议 V 与 U 审查同一个提交 **e9531b91e65721b6353566b24a35a5e1d716a84c**，父提交为生产基线 **1be418ac11b1df90e8291968b74f0a56ea16e70f**。本包为作者冻结与定向验证记录，独立签署仍待完成。[Draft #100](https://github.com/nazozero/nazo-state/pull/100)

## 源码归属

|层次|身份及差异|审查用途|
|---|---|---|
|A 外部迁移工具|#99 的 72282d256fe3ff9cd2a4148bb5b6c3b8be1257c7，比生产基线多或改动 25 个文件|迁移工具、迁移依赖与工作流|
|B 离线枚举|上轮归档 a9d7452e3821aa7ff943ee656983ed448a43ee797d051fb8fc437485316f5bff，相对 A 有 32 个文件差异（含证据）|独占完整枚举、源代封存、完整导出与文件发布|
|历史 A+B+C|归档 87f09dc4a17e32829fb61b05a8eed2a2ac8b6ef1f4a5b6eb824d8017754514c3，相对 B 有 33 个文件差异（含证据）|三机六排列导出、阶段诊断、整帧窗口与无 Checkpoint 对照|
|独立 C|e9531b91，Git tree 38c1da4ccce501b2f9e176af6ed95492a1fc6b91，相对生产基线改动 4 个运行时源文件、1 个测试文件与清单|只在已有 fixed-clock 字节打开入口及服务 Write/Sync 接入流式恢复|

两个原始 tar.gz 保持原始哈希。layers.json 逐文件给出三个历史增量两端的哈希或缺失标记。tested-inputs.json 对留存的 Linux 构建目录和原始归档逐字节比对，覆盖历史旧版 22 个、组合候选 23 个、拆分候选 17 个指定源码、锁、工具链及入口文件，全部匹配。拆分去掉 B 的枚举方法、工具和实验辅助入口，保留 C 的运行时实现，另加两项测试。根 Cargo.lock SHA-256 为 9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02。版本与 ELF Build ID 见 build.txt。

measured-elf.tar.xz 中有本轮实际的基线驱动、拆分驱动、服务 ELF，以及上轮四个正式 ELF 与两个诊断 ELF。用 ELF.sha256 逐个验证。拆分的正式测量使用两个全新的独立 Cargo 目标目录。早期共用缓存的驱动编译因误解析旧库而失败，未用于计时。CI 来自冻结提交的 [push](https://github.com/nazozero/nazo-state/actions/runs/47020759984) 与 [PR](https://github.com/nazozero/nazo-state/actions/runs/47020792286)，两者均成功。作业步骤与身份见 push-ci.json、pr-ci.json。

## V 的正确性入口

从帧头验证、流式字节解码、共用事务应用函数与兼容测试四处交叉阅读。[帧读取](https://github.com/nazozero/nazo-state/blob/e9531b91e65721b6353566b24a35a5e1d716a84c/src/journal.rs#L216) · [字节解码及暂存](https://github.com/nazozero/nazo-state/blob/e9531b91e65721b6353566b24a35a5e1d716a84c/src/durable/byte_recovery.rs) · [恢复应用](https://github.com/nazozero/nazo-state/blob/e9531b91e65721b6353566b24a35a5e1d716a84c/src/durable.rs) · [四项定向测试](https://github.com/nazozero/nazo-state/blob/e9531b91e65721b6353566b24a35a5e1d716a84c/tests/byte_reopen.rs)

- 帧长度和反码先检查。物理剩余长度不足时遵循已有的末尾截断规则；完整 CRC 错误返回 InvalidData，校验过的帧还要求事务数和有效载荷恰好耗尽。原错误类别及拒绝边界有定向对照，诊断消息文字可以因解码器而异。
- 专用分支可在 CRC 完成前构造由程序拥有的 Vec<u8>、期限和待应用操作。只对已读取的字节复制，操作数来自实际解码，不按声明数量预留整张表。错误时暂存操作及此前恢复的私有 Store 随打开失败释放，无可用句柄返回。CRC 优先于语法错误返回。此前有效状态的临时资源成本仍然存在。
- 64 KiB 是增量读取大小。跨窗口单条操作可扩大并保留窗口容量直到本次恢复结束。操作暂存向量、键值、已恢复状态与分配器开销均占内存。大帧、多条很小的操作以及接近地址空间上限的真实文件，没有无条件内存上界或抗 OOM 认证。
- 通用 Deserialize 保持 CRC 后调用。计数型非 Clone 对象测试验证坏帧不调用用户解码器，后继坏帧使已恢复对象释放。任意业务外部资源的重建仍有 G3 限制，尤其是替换时要求旧对象先释放与要求旧对象仍存活的两类合同相冲突。
- 原 WAL 编码器、提交器、帧顺序、Checkpoint 替换和目录同步继续使用生产实现。测试包含旧写新读、新 Sync 写回旧 Write 读、跨键删除、重复键、过期覆盖旧值、未来绝对期限、空值、跨窗口大键值、逐字节截断和开锁互斥。原 CI 的首错、故障注入、恢复及服务测试继续运行。
- lengths.jsonl 是新旧真实 ELF 的 10 个长度控制结果。覆盖反码错误、物理文件不足以包含 u64::MAX 声明帧、巨大事务数、溢出长度 varint、声明的值字节不足。完整坏记录保留原文件；物理短尾截断后原 8,192 条仍可读。真实设备断电、完整尾部整体消失、跨实例依赖和不可信时钟沿用原裁决。[#49](https://github.com/nazozero/nazo-state/issues/49) · [#78](https://github.com/nazozero/nazo-state/issues/78) · [#90](https://github.com/nazozero/nazo-state/issues/90) · [#92 生产里程碑](https://github.com/nazozero/nazo-state/blob/1be418ac11b1df90e8291968b74f0a56ea16e70f/docs/milestones/reliability-contracts.md)

## U 的性能入口

各机四轮新进程、顺序交替，每台复用上一轮对应机器的同一 8,192 条 4 KiB WAL，通过文件 SHA 对照。固定单一逻辑 CPU、热页缓存。单个打开计时至可用句柄；打开峰值取进程 VmHWM；本轮的生命周期列计入全部已知键的内容核验及析构。Memory 行单独计稳态 100 万次操作，计时止于循环结束，不是一项内存回收测试。

|场景|打开或热循环 ms 基线 / 候选|打开峰值 MiB 基线 / 候选|生命周期 ms 基线 / 候选|绝对时间中位数之比|轮内时间比的中位数|
|---|---|---|---|---:|---:|
|0js 4 KiB Checkpoint|44.035 / 13.172|68.35 / 36.21|49.09 / 17.66|0.2991|0.2878|
|78t 4 KiB Checkpoint|47.196 / 14.636|68.34 / 36.28|52.60 / 20.13|0.3101|0.3108|
|bad 4 KiB Checkpoint|47.059 / 14.822|68.31 / 36.28|52.40 / 19.13|0.3150|0.3174|
|0js 23 B，8,192 个独立帧|1.938 / 1.373|3.77 / 3.90|2.51 / 1.95|0.7084|0.7077|
|0js 通用 u64，8,192 个独立帧|1.034 / 1.033|2.85 / 2.86|1.22 / 1.24|0.9990|1.0052|
|0js 原生 Memory，80% 读 / 20% 覆盖|16.852 / 16.778|2.56 / 2.63|同左，仅热循环|0.9956|0.9980|

4 KiB 重开 12/12 对更快；短值 4/4 对更快但峰值上升 0.13 MiB。通用恢复与 Memory 各 2/4 对更快。源码范围未触及普通内存读写，通用帧恢复仍走原解码和 CRC，定向结果不授予全面性能非回归。U 可按各机 split.csv、env.json 与 summary.py 逐行复算，也可使用上轮 combined 下完整数据。

上轮六排列结果包含重开耗时、峰值 RSS、原生完整导出和完整 CLI。无 Checkpoint 的 8,192 帧控制及只放大窗口的反例仍在各机 controls.csv。Kevy Embedded 为 7.0.0；永久数据的完整 CLI 是同外层发布流程的实验适配。冷磁盘、差异持久化合同、长稳态和全面领先均未取得资格。此次拆分对照没有离线导出入口，历史端到端数据归于原来组合源码。[上轮完整绝对表和不利结果](combined/REPORT.md)

## 复现

在两个独立的 Git checkout 中分别检出上述生产基线与冻结候选。Rust 1.100.0、Edition 2024，x86_64 Linux；普通锁文件与构建参数保持一致。复核实测件可直接展开归档。

```sh
tar xf measured-elf.tar.xz
sha256sum -c ELF.sha256
# lengths.py 创建私有测试目录并清理。
python3 lengths.py baseline/probe split/probe
# 实测文件已存在时直接使用它。重新生成时记录新的 WAL SHA。
mkdir -p "$WORK/data" "$WORK/run"
offline/probe seed "$WORK/data" 8192 4096
cp baseline/probe "$WORK/run/base"
cp split/probe "$WORK/run/candidate"
(cd "$WORK/run" && python3 "$EVIDENCE/run.py" "$WORK/data/nazo" full)
python3 summary.py
```

从源码构建时仅把 probe.rs 放入各自的 examples/freeze_probe.rs。正式 PR 没有内置测量代码。ELF 调试段包含源码路径。以下命令须在相应 checkout 运行。

```sh
# 基线
CARGO_TARGET_DIR="$BUILD/base" cargo rustc --locked --release --features fixed-clock --example freeze_probe
# 候选
CARGO_TARGET_DIR="$BUILD/candidate" cargo rustc --locked --release --features fixed-clock --example freeze_probe -- --cfg split_candidate
CARGO_TARGET_DIR="$BUILD/candidate" cargo build --locked --release -p nazo-state-server
cargo test --locked --features fixed-clock --test byte_reopen
```

本次收敛到无 A/B 依赖的字节恢复候选。基线采用资格由 V、U 独立裁决；与 Kevy 的全面竞争资格继续保留原有限制。
