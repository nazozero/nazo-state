# S 可恢复检查点

独立分支 `research/49-modern-durability-cpr-leanstore` 建在 S 的 `c6fd3fb43baff6b8ac9972a48baa31fdd4214d39`。所有新增内容位于 `research/49-modern-durability/`。恢复研究从 [结论](README.md)、[历史边界](HISTORY.md) 及 [协议](PROTOCOL.md) 开始。工程并行入口为 [C / #86](https://github.com/nazozero/nazo-state/issues/86#issuecomment-7330874669)，[首个 S 公告](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7330870300)。

## 独立验证

本地实际编译器为 rustc 1.100.0，commit `0ef1bc386059596dada8fb65b50425aab2ea637a`，x86_64-unknown-linux-gnu，LLVM 23.1.5。各模型独立用标准库、Edition 2024、优化及 warnings-as-errors 编译。复验命令在本目录执行 `RUSTC=/absolute/path/to/rustc sh verify.sh`。先验证冻结输入和收据 SHA-256，再编译、运行并逐字比对。仓库只含文本。

| 可执行模型 | 被检查的命题与结果 | 范围 |
|---|---|---|
| [cut_model.rs](cut_model.rs) · [逐组收据](cut-receipt.tsv) | 5 组四请求状态机，171,285 个可达状态、430,847 次文件前缀组合恢复。独立参考按真正准入顺序重算逻辑 RMW，恢复器仅消费切点与绝对后像。覆盖部分窗口、未回复但已落盘、跨域同切点及三个交叠事务、EIO 在两种可能磁盘结果下的恢复、已观察 poison 后的最终健康检查、同连接后缀。另有固定轨迹 A 被扣住时 B 获 ACK，A 随后 EIO。 | 有限模型计数含不同状态下相同镜像的重复检查。每域一个逻辑键，一个待发布修改；模型读写集相等；整数帧位置代表已校验的帧边界。物理短写仅抽象为完整前缀或无尾帧。事件之间的读只可见已安装的状态。没有模拟内核、磁盘撕裂细节或运行真实用户回调。 |
| [open_model.rs](open_model.rs) · [收据](open-receipt.txt) | 33,750 条四步历史，两个终段扫描次序共 405,000 次恢复均符合参考。相同文件对应不同末值的反例；可读而未稳定的旧尾；尚未同步的 OPEN 后已有成功确认的反例。 | 两键、两域、两种路由，单一登记文件代，含重复零写打开与只读打开。验证每次写运行期的分界，不涵盖代切换、物理掉电及有效基底发布。 |
| [ttl_model.rs](ttl_model.rs) · [收据](ttl-receipt.txt) | 普通固定字节，1,000 条历史、50,000 个切点/前缀/恢复时钟组合与完整 Put 相等；有序取消过期能找回旧基值，缺基值的混合帧原子拒绝，乱序会误改重建的新实例。 | 接纳时钟单调，单物理顺序、原子整帧，假设自包含一致基底。Serde 可观察行为、回拨和通用 API 保持 [#78 原裁决](https://github.com/nazozero/nazo-state/issues/78#issuecomment-7319290291)。[详细语义](TTL.md) |
| [physical_alias.rs](physical_alias.rs) · [收据](physical-alias-receipt.txt) | 13,824 个三记录组合还原每一条原始字节。固定 4 KiB 前缀的人工控制从 268,060 到 6,365 B；首字节变化的控制从 268,060 到 268,125 B。 | 这是外层帧已验证的可逆内部编码模型，以精确比较决定引用，另做内层 CRC。8 KiB 最近字面量锚、无跨锚链。原逻辑回放仍需原来每次 Encode/Decode。未测真实 CPU、磁盘性能。详见[编码边界](physical_alias.md)。 |

本地代码、收据、研究来源、未覆盖边界和工程进入门都在同一目录。没有重复 S1–S4、预写满、桶 COW、普通异步 WAL、局部对象或完整引擎性能实验。真实 power cut、云存储断电保证、完整候选整合、生产晋级、G3 特殊资源及全面替代均不在本轮已验证项内。

## 补充的机制与实际格式验证

- `sh verify.sh` 另执行 [batch_model.rs](batch_model.rs)。同域两个不同键共用一次同步、另一域先 ACK；包含只读键 0/2、只改键 3 的跨域事务。4 个固定调度、48 个检查节点、1,088 次逐字节前缀观察，980 次有短尾、34 次在 EIO 状态（分类可重叠）。每个已准入的本地事务仍有独立的完整帧，跨域切点须等待硬化和安装完成。坏完整 CRC、无资格的排队 EOF、同键 guard、成功及 EIO 后的顺序后继均有对照。该模型使用 8 B 测试帧与两个持久域，真实内核同步、线程锁/唤醒以及到达分布留给工程。[运行输出](batch-receipt.txt)
- [真实 WAL 定向对照](physical_alias.md) 使用 Rust 1.100.0，另按 af3f425 的 Cargo.lock 离线编译。7 个输入文件 Git blob 核对通过。三个真实 WAL 共 78 帧逐条解码还原，再通过原公开 API 重开。已有历史矩阵、性能实验均未重跑。存档是小样本的[逐组文本收据](alias_real_fixture.tsv)，适用范围在[源码清单](alias_real_fixture_notes.txt)。若本地 Git checkout 含 af3f425 并可用其锁定依赖，执行 `sh alias_real_reproduce.sh /path/to/nazo-state`。它建临时目录，不写调用方的工作树。
- 工程复核入口已固定 [第一次协议交换](https://github.com/nazozero/nazo-state/issues/86#issuecomment-7330874669)、[实际 WAL 正负控交换](https://github.com/nazozero/nazo-state/issues/86#issuecomment-7331058993) 和 [#49 的中间检查点](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7331039582)。
