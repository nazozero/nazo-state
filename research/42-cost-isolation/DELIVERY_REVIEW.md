# #42 交付与可复现性独立核验

本审查检查本地准备归档的**文本证据**以及固定源码的恢复能力。没有再跑性能、没有重新构建正式 ELF，也没有写入 GitHub。现有公开源码对象与本地研究证据是两件事：下文确认 tiny 的公开 Git tree；本文件不证明完整研究档案已上传。最终采用决定以 [阶段 checkpoint](FINAL_CHECKPOINT.md) 和[公开 API 复核](PUBLIC_API_REVIEW.md)为准：保留生产基线，三个候选均未晋级。

## 从公开基线独立恢复

在新的空目录中实际执行了 [reconstruct_sources.py](reconstruct_sources.py)。它仅使用仓库中公开的 af3f425 对象、三份 SHA-256 已核验的文本补丁、原构建清单；未读取候选 Git 对象来生成结果。每个候选均单独从同一基线恢复。下表的文件数和字节数指恢复出的源码快照，不含其临时 Git 目录，也不含目标文件。

| 快照 | 恢复的 Git tree | 文件 / 字节 | 与被测身份的关系 |
|---|---|---:|---|
| af3f425 | b7ead690d2b0ed4992d55c7a4968af5566a0ee24 | 108 / 1,283,955 | 完整基线树 |
| lazy durable clock | e80f553c2691e91a6279850f1b323386f4803497 | 108 / 1,289,055 | 完整本地 feccef1 树 |
| reader reservation | 10a8bc0a473d8c18c0fd8496e78f6aedf1730658 | 109 / 1,304,506 | 与 333cf67 的 9 项被测构建源逐字节一致；不是历史完整树 |
| tiny transaction clock | 2302c306b4299c36b68807a6f461727f536f43d5 | 108 / 1,286,189 | 完整本地 352140a 树；也是公开 2e2dd3d9 的完整树 |

reader 历史完整树为 `9c31bb1e7e010b0cb44cdcee9fdd93fab4bf7bda`。代码补丁含生产变更和 reservation 测试，但不含历史 `research/42-reader-reservation/` 的六份旁证：README、SHA256SUMS、compiler.txt 以及 clippy、all-features、no-default-features 三份日志。此差异不影响已核对的构建输入；不能据此宣称还原了历史 commit 的全部文件。详细身份见 [candidates/manifest.json](candidates/manifest.json)。

另经 GitHub 只读 Git Commit API 核验，[公开 tiny 源码 commit](https://github.com/nazozero/nazo-state/commit/2e2dd3d9e9b04fa280e543924f0751f81a061ef5) 的 parent 为 `af3f425c13d345e168eddb91dec60ee53baee237`，tree 与上表相符；本地和公开 commit ID 本身不同。详细记录见 [PUBLIC_SOURCE_IDENTITY.json](PUBLIC_SOURCE_IDENTITY.json)。

## 构建输入、测量程序与结果

- 完整 durable-path 的 baseline/lazy/reader 分别核对 8/8/9 项源码。恢复脚本从未修改的历史构建脚本提取 manifest 模板，以基线 acceptance 锁文件的精确包块和依赖闭包重建完整锁文件。三份项目均得到同一份 7,620 字节 Cargo.lock，SHA-256 为 `e7fdbfeec67a086eeaf4825bbbf519b385b1c995a1960d1979250c43d1e17a4a`；实测 main.rs SHA-256 为 `3d8f374622b131422ec11bac94195367abe7a6b272e0fb46324c368500852e33`。[原始 BUILD](full-path/results/fixed-001/BUILD.json)
- 公开 acceptance 的每个变体均从重建快照核对 34 个原构建输入。两方 25 个 acceptance 文件逐字节一致；生产输入只有 src/store.rs 有差异，Cargo.lock 没变。[acceptance BUILD](acceptance-control/BUILD.json)
- 普通 memory V2 和 tiny 两个隔离 harness 各六项原始固定摘要（Cargo.toml、Cargo.lock、prepare.py、run.py、source-manifest.json、src/main.rs）均与各自的正式 plan 完全一致。四个诊断项目的 source-manifest 所列源均能由其归档模块字节复算；S4/A2 普通模块等同 baseline，不代表各自整个引擎或 ELF 相同。
- 文件保留明确区分预热、资格、正式测量与 V1，不靠混合修订或池化样本增加显著性。正式公开 API 80 进程固定目录含 241 个直接文本文件、4,018,439 字节；durable-path 90 进程目录含 92 个直接文本文件、218,136 字节。独立数值结论、统计限制见 [NUMERIC_REVIEW.md](NUMERIC_REVIEW.md)、[TRANSACTION_CLOCK_REVIEW.md](TRANSACTION_CLOCK_REVIEW.md) 和 [PUBLIC_API_REVIEW.md](PUBLIC_API_REVIEW.md)。
- 本审查仅重建并核对源码，不以重编 ELF 代替原始证据。原 ELF SHA、命令、Rust 版本和 Cargo 依赖身份见各自原始清单。官方 Redis、Valkey、Kevy 来源边界见 [REFERENCES.json](acceptance-control/REFERENCES.json)；归档不含 server ELF、二进制依赖、Cargo cache 或 Rust 工具链。

## 归档范围及复查办法

本次本地快照包含 **513 个文本文件、7,054,345 字节**（含本审查当时的文件内容，范围限本研究目录，非整个 Git 仓库）。这是一次带时间顺序的审核；后续新增最终 manifest 或修改报告时，请再运行 [delivery_inventory.py](delivery_inventory.py) 取得新的总数、每文件字节和 SHA-256。输出清单应在受审目录以外，避免自引用。

普通 git add 会遗漏两个 historically ignored 的实测结果目录。下表是精确的附加白名单，而不是递归 force-add 整个研究树的授权。可由脚本的 `--list-results0` 输出这 42 个完整仓库相对路径；未知文件会导致核验失败。具体安全的 staging 和编译命令见 [REPRODUCTION.md](REPRODUCTION.md)。

| 必须包括的目录 | 文件数 | 字节 | 必含内容 |
|---|---:|---:|---|
| memory-control/results/fixed-v2 | 9 | 198,428 | plan、summary JSON/Markdown，1/4 caller 各自的 JSONL、stderr、环境 |
| transaction-clock-control/results/fixed-five-processes | 33 | 276,452 | plan、summary JSON/Markdown，10 个 PID 各自的 JSONL、stderr、环境 |
| memory-control/history/v1 | 9 | 46,638 | 已跟踪的历史资格源码、构建回执、说明；不含已忽略的 ELF，不并入 V2 |
 
文件级检查在候选清单中未发现 target、缓存、二进制目标、ELF、NUL、非 UTF-8、链接或该扫描器覆盖的常见凭据格式及超长连续 Base64。这不是通用机密检测证明；环境与构建记录中保留可解释实验所需的旧绝对路径。不要将工作区所有未跟踪文件或历史运行数据目录整体发布。

## 尚不能据此声称

- 逻辑上合法的 TTL 快照推迟、原生 tx2 局部收益、以及对 P2/S4/A2 补丁 clean apply，不构成组合构建、故障测试或完整公开 API 无退化证明。完整公开 API 的不利读数仍在档。
- 来宾线程 affinity 不证明物理核独占；调度、quota、缓存/布局等尚未分离。A/A 的幅度限制微小差异的归因；没有完整 PMU、跨硬件复验。
- 当前有限矩阵不是对任意值大小、持久保证、故障注入、真实掉电或长时运行的验收，也没有在此轮为每个候选重做完整 crash campaign。不把未达样本门槛的 P99.9、未公开的 per-worker HDR 原始桶或逐次内存峰值补成事实。
- 服务端 TCP/EVALSHA、Kevy 官方 atomic_all_shards 与 Nazo 原生事务只在约定的成功整数 counter 语义比较；tx2 不是 64B 任意载荷事务，不声称失败或回滚合同相同。普通 Vec64 操作和隔离诊断使用的固定 64B 原生对象也不能互换。
- 源码、依赖清单与旧机器码哈希足以归因历史样本；不同路径、linker、系统和外部缓存上不承诺生成字节完全相同的 ELF，更不承诺重现同一测量数值。
