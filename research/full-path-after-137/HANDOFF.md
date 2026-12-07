# PR #138 接续记录

原会话的九个提交截至 5111bc78。产品基线为 73510f48，冻结候选为 dbfa8000。原始 A/B 归属、反例与第一阶段裁决在[主报告](README.md)中。

## 已核实的验收

- 冻结树的标准 CI [47852323983](https://github.com/nazozero/nazo-state/actions/runs/47852323983) 通过。综合运行 [47852324070](https://github.com/nazozero/nazo-state/actions/runs/47852324070) 的 11 个 Linux 面板及 Linux ARM 测试通过。macOS 15 作业取消，独立的 [macOS Intel 运行](https://github.com/nazozero/nazo-state/actions/runs/47857135953) 固定到同一产品 SHA 并通过。
- TCP Memory、Write、Sync 分别在连续 1,800 秒内校验 97,589,248、87,801,600、11,595,904 条命令，Write 与 Sync 均完成最终重开。嵌入式 1,800.479 秒校验 575,424 次操作、60 次 Checkpoint、6 次重开和 900 次自然到期。周期采样中 PSS 为 2,747–2,779 KiB，文件描述符为 9，线程为 1。
- 原冻结机的固定到达不利观测保留。两台新增主机，各臂各有 393,216 笔 64 KiB GET。在 AWS 上 A/AA/B 的计划至末字节 P99.9 为 281.903/227.610/135.943 µs，Azure 为 640.337/510.931/543.490 µs。每台六轮内 B/A 的 P99 比为 1.059 和 1.078，均为 5/6 较慢。跨主机的极端尾差异不能归因到单一修改。[两台复验](https://github.com/nazozero/nazo-state/actions/runs/47855269292)
- 241 个 WAL 介质差分案例中，141 个有效历史追加后两版目录同摘要，100 个损坏历史都拒绝且文件未变。28 次补充介质测试、16 窗 Rust 与 TCP 互操作、4 窗 16 KiB 热键跨版本强杀收据均可独立复核。三线程批量测试覆盖 6,144,000 个读取位置。

## 本次接管新增验收

从 GitHub 官方 ZIP 重新核对三个源码阶段和两台复验，不重跑已完成的 30 分钟长稳。保留原始 ZIP、成员摘要及实际作业状态。重跑历史 512 KiB DEL、SET NX 的成功与失败、MSET、SETEX、共享热键和常规尾延迟，逐条验回复，覆盖生产基线、冻结候选、Redis、Valkey。并行隔离嵌入式类型化批读的临时分配、数值公开接口、WAL 证明摘要和 TCP 接收扩容。新的实现须有独立机制证据、端到端对照和正确性证据才并入产品。本次接续在原 #138 分支完成。

## 新产品冻结

此提交的唯一产品改动是在 prefix::verify 中直接核对已有 45 B 票头。写入器的序列化、持久化及确认逻辑沿用 dbfa8000。合法头恰好满足 generation、非零 sequence、len 与其补码、以相同 lane 标识为种子的前 40 B CRC、末尾封记这五个条件。其余字段原本从输入读出再写回原位，直接对原字节计算 CRC 等价。三个长历史形状分别取得耗时比 0.866、0.840、0.873，均 10/10 轮较低。128 条时为 1.071；16 KiB 独立键 Sync P99、样本 P99.9 比为 1.039、1.212，保留此次不利观测。合并四次链摘要更新的另一实现长历史 CPU 增至 1.147 倍，未采用。[独立因子、恢复与写入测试](https://github.com/nazozero/nazo-state/actions/runs/47860598309/job/146773341614)

同一批实验拒绝了栈内联引用列表和限制接收容量两个原型。逐笔数值基准已经补测生产 DecimalI64 入口，结果、Kevy 对照与 API 适用范围见[嵌入式复核](continuation/embedded/README.md)；接收缓冲与时戳见[TCP 复核](continuation/TCP-REVIEW.md)。下一步为复核新产品树的正式 CI、四个 30 分钟面板、同行与跨版本验收，并对同键 Sync 回复所有权做一次限界对照和归档。

## 第四个补充实验及归档进度

最终产品为 `b8c1a6ee4ffde7a4759fd5a151e344e34ee3af74`，src 树 `74629ed93e96ef118f21e8a15cb8f2b08d449c72`，crates 树 `23f848a6bd1bb159a4cc4d18b0e572b9f6ddd66d`。V 的实际 prefix.rs 字节与独立实验中的 verify.patch 完全相同。两名复核者分别从等价条件和所有调用路径核对了接受集合，1,037,205 对独立扰动没有发现旧/新谓词分歧。[证明和调用链](wal-followup/VERIFY-REVIEW.md) · [实测介质和对照](receipts/hosted/isolated/continuation-wal.zip)

四调用者逐笔 Sync 的同键等待者回复实验已经完成。320 个无插桩窗口核对前值与重启后的状态，合计 327,680 笔 ACK。另有 20 个插桩窗口，4,666 个非空组真实包含 8,784 个等待者。复用回复列表可以少申请一个 Vec；让 WAL 帧在解锁后才释放时，64 KiB 负载实测一个组最多把 196,680 B 容量带过解锁点，墙钟与 CPU 比为 1.041、1.008。保持原释放时点的版本在 16 KiB 同键同值/逐笔变值的墙钟比为 1.006/0.985，CPU 比为 1.011/1.001。独立键 P99/P99.9 为 1.125/1.254，四个独立键插桩窗都没有触发分组。两版均不采用。[所有原始窗口和机制计数](receipts/hosted/sync-replies/handoff.zip)

原冻结阶段和复验 ZIP 已在 5ff1628b 登记。类型化、接收、WAL、同步回复和第一台大对象历史补测均完成归档。后者的 512 KiB 删除在 dbfa8000、Redis、Valkey 上分别为 18,325、35,330、49,219 条/s，删除后 PSS 分别为 5,733、53,235、53,128 KiB。旧的分配器干预证实延后归还页面会改变 PSS 和回填成本；当前数字不足以把所有差距归于分配器。所有臂关闭持久化。128 个观测的每轮大对象格只报告吞吐和资源。[第一台详细表](receipts/hosted/frozen-large/large-commands.csv) · [旧版重填与页回收对照](../full-path-44325/RESULTS.md)

当前未完成事项是取得新产品两条集成运行的完整原件，逐格核对兼容性、持续运行和同行面板，再记录采用与合并结果。已进入 [新产品综合验收](https://github.com/nazozero/nazo-state/actions/runs/47861665924) 和 [最终大对象同行复验](https://github.com/nazozero/nazo-state/actions/runs/47862056192)。如须接管，先读取此两次运行及本目录的 receipt 索引。
