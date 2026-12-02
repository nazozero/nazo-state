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
