# Nazo-State #92 最终独立采用资格审计

**签署对象**　`1c61ec1d114f88221fb79abda2dbc058ca0b823b`，Git tree `42b99eb40760f839e9ad515b508fb7f29e345b5e`。

**签署结论**　本轮独立签署实例级 Memory、Write、固定 completed 前缀屏障及 Sync 的限定正确性，认可其最小架构与限定故障合同。未发现阻断本次工程里程碑的运行时缺陷。DOC-1 修复通过。另有一处 checkpoint 错误说明超出实现，具体边界如下。阶段采用须由产品所有者接受该边界、性能与运维风险。#92 的合并及发布另由所有者决定。[冻结 PR][pr]

**身份与方法**　本轮为全新审计会话，未参与候选实现、作者实验、U 测量或原 V 技术审查。判断来自固定 Git 对象、源码控制流、原合同、交错驱动与事件收据。本轮独立比对文件、检查事件顺序与 inode、复算 U 的配对中位。没有执行引擎或性能矩阵，没有下载或重验二进制归档。引述的进程、ELF 与运行结果保留原执行者身份。

## 对象与证据归属

| 对象 | 本轮核实的用途 |
|---|---|
| `5498d2ee` → `ce422b49` → `3c439011` → `1c61ec1d` | 依次为本次回读的 main、运行时实现、原冻结候选及作者证据、DOC-1 最终候选。逐项核对直接父子关系。 |
| [F 原表][ft]、[工程交付][fc] | 220 个定向测量进程、18 个诊断进程、19 个故障控制、5 组 RESP 控制。 |
| [U 原件 `6fe11ad2`][u]、[逐轮数据][ud] | 独立性能执行；主候选性能 ELF 的登记 SHA-256 以 `70be7f66` 开头。 |
| [汇总与补证 `fe836dc1`][c] | C 收录 U 结果，并交付五项确定性交错。控制 ELF 的登记 SHA-256 以 `3df78fc3` 开头，归属作者侧补证。[身份收据][ci-id] |
| [S 最小合同][s]、[前缀补充签收][sa] | 正式语义以 completed 为界。原报告取最大已准入票的要求只适用于更强入口。 |
| [V 技术复核 `8d780da7`][v] | 原 V 明示参与实现并拒签独立身份。其 [CI][vci] 在该审计提交上核验源码身份和既有事件。 |

**最终差异。** 从两个根 tree 只向内容不同的子树递归，恰有六个文件差异。下表是完整清单。唯一变更的 Rust 文件共 19 行增加、8 行删除，27 行全部是 `///`。逐字节移除这类注释后，两份文件同为 16,788 B，SHA-256 均为 `c4cd38117284e8a8512de73f114daa1ca4f732363824cc0bc121819dc790d648`。根 Cargo.lock SHA-256 为 `9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02`。最终头没有增改可执行逻辑、API 签名、格式、依赖、默认值或 CI 工作流。原实验可支持相同运行时逻辑；其 ELF 继续归属于原提交。[完整补丁][diff] · [DOC-1 交付][doc]

| 文件 | 增 / 删 | 内容 |
|---|---:|---|
| `README.md` | 6 / 3 | 限定逐笔同步与 TTL 修改的适用类型 |
| `docs/design.md` | 4 / 2 | 写清期限变更的发布条件 |
| `docs/semantics.md` | 18 / 8 | 区分 OS 写、稳定确认和重开 |
| `src/durable.rs` | 19 / 8 | 共享类型和五个公开方法的 Rustdoc |
| `research/doc1-92/CHECKPOINT.md` | 56 / 0 | F 修复交付及复现方法 |
| `docs/convergence/source-manifest.json` | 12 / 8 | 清单从 181 项到 182 项，四项摘要更新，新增本次交付记录 |

最终头 [push CI][push] 与 [PR CI][prci] 均为 success。F 记录 Rustdoc 严格检查及 3 项 doctest 通过。上述状态用于识别已运行的检查。

## 源码裁决

| 范围 | 支持签署的事实及边界 |
|---|---|
| Memory 与最小架构 | 相对生产基线，原生 Store、批量核心、时钟、根 Cargo.toml/Cargo.lock、服务 reactor 和 RESP 解析器的 Git blob 相同。普通 Store 保留借用读与原生发布，热路径不执行 WAL 编码、提交票分配或持久化同步。持久类型用 const bool 复用现有 committer、单 WAL 和恢复器，无新后台线程、持久水位或逐键模式。服务新增命令分派，源码隔离不能给出整机性能结论。[类型与约束][types] · [入口][cli] |
| Write 与 Sync | 锁内连续出票并取走整个待写批，仍按每笔事务单独写头和 payload。两次 `write_all` 完成后，Write 才允许推进 completed；Sync 还须等整批 `sync_data` 成功。修改者持有所涉分片锁，随后原子发布再成功返回。只读和全 Keep 不追加帧；非空批删可能为缺失键写 tombstone。[提交][commit] · [写帧][frame] · [原生发布][pub] |
| 固定前缀与依赖 | 捕获点是提交锁下读 completed。凡捕获前成功返回且产生 WAL 帧的修改，均有票号 ≤ 捕获值。整批中尚未回包的完整帧也可能被包括。receipt 的私有 owner 借用固定本次打开的实例；实际同步独占当前 journal，可以顺带稳定后续帧。固定的是最低确认范围，无队尾追赶、截止时间或公平性承诺。单实例 B 读取 A 后再写，A 的帧在 B 之前，包括 B 将依赖键声明为 Keep 的情况。跨实例与外部副作用需应用另行保护。[票据][receipt] · [提交锁与屏障][commit] |
| 跨分片与原生对象 | 静态事务以 Hash 加 Eq 判重，按分片序持锁，在同一时刻判定 TTL；动态批替换取最后的值，批删按唯一键计数，全碰撞仍查 Eq。批删会在锁内暂取条目，提交失败或展开时恢复。支持非 Clone、借用和 FnOnce；受支持的回调或编码错误不发布暂存修改，旧对象按原路径锁外退休。Hash/Eq/Drop 不得 panic 或重入，内部可变别名与库外副作用不获回滚保证。[原生事务][pub] · [批量实现][batch] · [原生与重开控制][wt] |
| Checkpoint 与退休 | 按同一顺序持有全部分片，取活状态并编码；取得 journal 后同步替代文件、rename、同步目录，最后安装新 fd 并释放旧 fd。屏障从不持分片锁，两个方向等待均有控制。旧 receipt 的逻辑效果被已稳定的新快照纳入或合法覆盖，票序在 checkpoint 中延续。目录同步报错时既不报告成功，也不继续在旧 fd 上确认；重开以实际可达一代为准。[取像][cp] · [文件安装][install] |
| 故障、恢复与兼容 | 短写/EINTR 允许续写。WriteZero、最终 EIO/ENOSPC、同步或安装 I/O 错误使受影响句柄失败，等待者被唤醒；已准入回调可与首错重叠。完整写出后报 Err 或丢 ACK 的事务可以恢复。健康 OS、文件及卷健在时，已 ACK 的 Write 应保有逻辑效果；系统故障可丢未同步后缀。沿用 NZSTATE1、长度与反码、CRC、Postcard 与现有重放器；仅修可识别的末尾短帧，足长坏帧拒绝开库。逐帧完整解码到尚未对外的 Store；同类型、同 schema 的 Write/Sync 可互开。[首错与唤醒][failure] · [帧校验][recover] · [解码与 TTL][decode] |
| RESP、ACK 与背压 | 无目录为 Memory，仅目录仍为 Sync，Write 需显式选取。`NZSYNC`、`NZCHECKPOINT` 在持久操作成功后回复；Memory 返回禁用错误。执行错误截回当前命令的临时回复，发 `-MISCONF` 后关闭并抑制本连接未执行后缀；失败实例上的后续数据操作受健康检查。已排入的先前成功回复得以保留，网络仍可丢 ACK。待发输出优先清空，输入、输出、连接预算沿用。inline 屏障与维护仍可阻塞其他连接。[命令][cmd] · [回复与背压][resp] · [五组控制][sc] |

**V7 的决定性核对。** 对五组原始事件读取 TID、阻塞系统调用、释放和完成顺序。Write 的末次 payload 写被扣住、Sync 的 `fdatasync` 被扣住时，同键原子读实等，独立冷读完成。固定前缀控制中，在途写等待期间捕获 2，写成功后捕获 3。五组共有 7 次指定线程的 futex 等待，12 次 receipt 完成都能各自对应同一线程在正确 inode 上成功返回的 `fdatasync`。在先 rename、后释放目录同步的控制中，屏障等待后同步新 inode `30078346988`，旧 inode 为 `30078346963`。两种换代顺序随后均写新值、确认旧票与新票，SIGKILL 后先复制原 WAL，再从副本重开，核值均为 3。此前两个驱动观测失败（文本缓冲、受屏蔽的 wchan）保留且不计入通过。**签署这两种换代、固定前缀和成功重开的依赖闭包。** [原始事件][events] · [驱动][driver] · [复现与失败尝试][repro]

19 个故障收据还给出一对不能互换的结果：部分 payload 写后出错，重开得旧值 1；完整写后注入 EIO，句柄报错并失效，重开得新值 2。另有真实同步调用前、后分别注入 EIO，以及临时文件和目录同步失败。它们验证程序面对这些返回值的行为。构造后缀丢失或足长坏 CRC、健康内核下 SIGKILL、设备物理掉电属于不同故障证据。即便已确认的前缀完好，后来损坏的完整后缀也可能令整库拒开。[故障原始收据][fault] · [故障合同][rel]

## DOC-1 与 checkpoint 错误用语

**DOC-1 通过。** 最终 Rustdoc 的 `set_expiration`、`replace_many_owned`、`remove_many_owned`、`transaction` 及 `remove` 均准确区分实例选择的 Write/Sync 发布条件。README、design、semantics 和共享类型说明与之相符。[修复差异][diff]

**另有一条过宽承诺，拒签其字面含义。** 公开可靠性文档第 90–92 行称 checkpoint 失败会使句柄失效。源码在取得 journal 前先采样时钟、换算期限、执行 `postcard::to_stdvec`；这些步骤可直接返回错误。例如已成功插入的值在下次序列化时返回 Err，checkpoint 即无法生成快照。在没有其他并发故障时，这条路径不写替换文件、不设置 failed，健康句柄仍可读并调用屏障。这是源码反例。既有 TTL 测试实际演示了可拒绝编码的值；直接的 checkpoint 测试则验证了临时文件 I/O 失败会使句柄失效。两者的实验入口不同。本轮签署 S 的“准备错误可早退、终结性 journal I/O 错误失败关闭”语义。对外使用该句时须限定为 **checkpoint 的 journal I/O 失败**；实现无需为准备失败新增毒化。这项说明不阻断按上述范围阶段采用。[公开原句][word] · [早退位置][cp] · [可拒绝编码的值][serde] · [checkpoint I/O 反例][cp-test]

## 产品所有者的采用条件

| 必须接受的风险 | 已有证据 |
|---|---|
| Memory 性能可能回退 | F 四调用者 4 KiB 短窗吞吐 **−10.3%**、CPU/op **+24.6%**，两项四对均不利；P99.9 配对中位 **+46.0%**。补充长窗吞吐中位反转为 1.099×，范围 0.739–1.972×。U 六对短/长窗吞吐中位 1.003/1.014×、CPU/op 0.994/0.989×，短窗仍有 0.863×、0.948× 等不利轮。U 的这组 Memory 数据未逐笔计时；另一 ELF 的单次分布不能补作 P99.9 正式复验。回退原因未定。[F 原始表][ft] · [复算][c] · [U 原件][u] |
| Sync 尾部单轮可能显著变慢 | U 的 64 B、1/4 调用者各六对，每进程 102,400 个写样本，正式 P99.9 配对中位 0.976/0.810×。四调用者最差单轮 **1.667×（+66.7%）**，P95 有 4/6 轮、计时吞吐有 5/6 轮不利。F 原短窗 P99.9 的 1.067/1.162× 同样保留，每进程 12,288 样本。[U 逐轮数据][ud] · [汇总][c] |
| 业务承担稳定确认与资源成本 | Write 成功仅表示完成 OS 写并发布。业务需要稳定决定时主动取屏障或 checkpoint；若读者据已发布值立即发放外部权益，应选 Sync 或由业务保护其前驱。无自动 RPO、硬延迟、WAL、RSS 或磁盘空间上界。checkpoint 全分片停顿、同时需要新旧文件；恢复须扫描历史并驻留有效值。八轮回收控制不能推导长期上界。[产品合同][rel] · [U 维护观测][u] |
| 故障模型与可用性有限 | 设备与文件系统须兑现同步及命名顺序；没有真实设备掉电、恶意回滚或任意坏介质修复认证。保留 G3 外部资源反序列化/析构限制，可信时钟、墙钟回拨可能恢复旧 Put 的边界，以及跨实例事务和读依赖限制。服务仍可能被其他连接的同步拖住。[S 合同][s] · [候选合同][rel] |

**最终资格。** 在上述范围内，独立正确性、实例级最小架构、限定故障合同通过。**阶段采用有条件支持**。全面性能非回归、持续尾延迟 SLO、长期资源上界、真实掉电认证，以及相对 Kevy Embedded、Redis、Valkey 的等价合同全面性能领先与直接替代资格，均未取得。本轮可靠性合同分离专项结案，等待产品所有者裁决。[交接](HANDOFF.md)

**签署人**　本轮独立审计会话（ChatGPT），2026-12-02，北京时间。签署只覆盖页首候选。

[pr]: https://github.com/nazozero/nazo-state/pull/92
[ft]: https://github.com/nazozero/nazo-state/blob/3c439011f05ada6fac7a11abcede1ac4f17c712d/research/write-contract/TABLES.md
[fc]: https://github.com/nazozero/nazo-state/issues/91#issuecomment-7341179093
[u]: https://github.com/nazozero/nazo-state/blob/6fe11ad23aa1f4e358505d96da06a9dda0416ab2/research/u21502/REPORT.md
[ud]: https://github.com/nazozero/nazo-state/blob/6fe11ad23aa1f4e358505d96da06a9dda0416ab2/research/u21502/evidence/summary.json
[c]: https://github.com/nazozero/nazo-state/blob/fe836dc19fd18530ec070e8b8954ff755b4ee3fa/research/reliability-acceptance-92/REPORT.md
[ci-id]: https://github.com/nazozero/nazo-state/blob/fe836dc19fd18530ec070e8b8954ff755b4ee3fa/research/reliability-acceptance-92/results/control-identity.json
[s]: https://github.com/nazozero/nazo-state/blob/fe836dc19fd18530ec070e8b8954ff755b4ee3fa/research/reliability-acceptance-92/inherited/S-CONTRACT.md
[sa]: https://github.com/nazozero/nazo-state/blob/fe836dc19fd18530ec070e8b8954ff755b4ee3fa/research/reliability-acceptance-92/inherited/S-prefix-addendum.md
[v]: https://github.com/nazozero/nazo-state/blob/8d780da73b796236ce518691498eceb930fc778e/research/final-signoff-92/REPORT.md
[vci]: https://github.com/nazozero/nazo-state/actions/runs/46874524828
[diff]: https://github.com/nazozero/nazo-state/commit/1c61ec1d114f88221fb79abda2dbc058ca0b823b
[doc]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/research/doc1-92/CHECKPOINT.md
[push]: https://github.com/nazozero/nazo-state/actions/runs/46876832522
[prci]: https://github.com/nazozero/nazo-state/actions/runs/46876850701
[types]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/durable.rs#L24-L106
[cli]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/crates/nazo-state-server/src/main.rs#L239-L254
[commit]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/commit.rs#L40-L125
[frame]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/journal.rs#L113-L143
[pub]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/store.rs#L505-L703
[receipt]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/durable.rs#L37-L68
[batch]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/store/batch.rs#L29-L197
[wt]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/tests/write_contract.rs#L28-L167
[cp]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/durable.rs#L430-L455
[install]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/journal.rs#L156-L177
[failure]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/commit.rs#L148-L172
[recover]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/journal.rs#L191-L245
[decode]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/src/durable.rs#L171-L221
[cmd]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/crates/nazo-state-server/src/engine.rs#L649-L675
[resp]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/crates/nazo-state-server/src/main.rs#L140-L212
[sc]: https://github.com/nazozero/nazo-state/blob/3c439011f05ada6fac7a11abcede1ac4f17c712d/crates/nazo-state-server/tests/linux/write_contract.py#L44-L104
[events]: https://github.com/nazozero/nazo-state/blob/fe836dc19fd18530ec070e8b8954ff755b4ee3fa/research/reliability-acceptance-92/results/controls.json
[driver]: https://github.com/nazozero/nazo-state/blob/fe836dc19fd18530ec070e8b8954ff755b4ee3fa/research/reliability-acceptance-92/control/run.py#L106-L182
[repro]: https://github.com/nazozero/nazo-state/blob/fe836dc19fd18530ec070e8b8954ff755b4ee3fa/research/reliability-acceptance-92/REPRODUCE.md
[fault]: https://github.com/nazozero/nazo-state/blob/3c439011f05ada6fac7a11abcede1ac4f17c712d/research/write-contract/results/ci-ce422b4/directory-sync-46848324878-1/write-faults.json
[rel]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/docs/RELIABILITY.md
[word]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/docs/RELIABILITY.md#L89-L92
[serde]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/tests/ttl_durable.rs#L275-L309
[cp-test]: https://github.com/nazozero/nazo-state/blob/1c61ec1d114f88221fb79abda2dbc058ca0b823b/tests/persistence.rs#L95-L115
