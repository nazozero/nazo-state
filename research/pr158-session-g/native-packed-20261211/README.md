# 会话 G：Native TS 私有结果块无损压缩候选

## 动机与源码边界

本候选的源码父提交为 `6d3a294a5842630c5371b8abed2e6cbaa12bdd24`，专项分支为 `research/pr158-session-g-native-ts-packed-20261211`。它继承该提交已经验证的 Native TS 查询、ACL、逻辑数据库、LATEST、COUNT、预算及 F 的拓扑故障修复。

此前 [真实 Native 协议研究 run 48776681734](https://github.com/nazozero/nazo-state/actions/runs/48776681734) 比较了旧 Lua 路径与 `c7b15a78da72346f3a70eeaec6bd81065baa7faa` 的 Native v1 路径。大时间戳 raw 查询的分片响应从 **8,795 B 增至 33,058 B**，请求与响应合计从 **11,451 B 增至 33,220 B**。这分别约为 3.759× 和 2.901×；吞吐或服务 CPU 的改善不能抵消这项网络成本转移。该原始反面继续保留，不能用本候选替换或重写历史结果。上述测量不是对本候选或其 `6d3a294a` 父树的新测量。

本次只修改 server 内部的分片协议与结果编码。核心 `TimeSeries` / `Chunk`、持久化格式、公共 TS 回复、依赖集合、`Request` 结构以及事务 `Keys` 的字段和尺寸均不变。版本通过已有查询链显式传递，不增加 TLS、常驻缓存或普通 KV 路径检查；`operation_args` 保持原来的 `(milliseconds, Args)` 返回结构。

## v2 结果块

v1 请求继续得到原 `nazo-ts:1` 标记和原始 sample bulk，字节格式不变。v2 使用等长的 `nazo-ts:2` 标记；每个样本块独立选择以下表示：

| 表示 | 线格式 | 选择条件 |
|---|---|---|
| 原始块 | 一个 bulk，按顺序写入每条样本的 LE `u64 timestamp` 和 LE `f64::to_bits()`，共 `16 × count` 字节 | 压缩表示不能严格减少完整 RESP 字节时使用 |
| 压缩块 | 二元素数组 `[bulk "dxr1", bulk payload]` | 包含数组、codec 标记、bulk 长度与 CRLF 的**完整 RESP 大小**严格小于原始块 |

payload 的 24 字节头依次保存 LE 样本数、第一条时间戳和第一条值的原始 bits。后续时间戳使用 wrapping delta-of-delta，以精确的位运算 zigzag 和 ULEB128 编码；值使用相邻 `f64` bits 的 XOR，只写非零字节窗口。控制字节的高位表示有非零时间差变化，低七位表示 XOR 窗口。delta 不变且值 bits 相同时，使用通用重复 token 和非零 run 长度；它适用于任意满足该关系的数据，不识别特定基准。

编码器先遍历已有结果切片，计算精确尺寸；只有更小时才再次遍历并直接写入既有回复 `Vec`。它不创建完整样本块的临时压缩 `Vec`。尺寸已不可能胜过原始块时可提前结束估算。两个遍历都有实际 CPU 成本，当前没有把它们视为免费，也没有据此宣称 CPU、吞吐或内存改善。

整个转换只操作整数与 float bits；支持完整 `u64` 时间戳、逆序、重复时间戳、wraparound、正负零、无穷、NaN payload 和 signaling NaN bits。它不调用会规范化 NaN 的 `Chunk::append`，也不借用要求严格递增时间戳的存储 chunk 构造器。LATEST 状态、聚合、过滤、方向和对齐后的 COUNT 都由原有查询逻辑完成后再编码。

## 大小、内存与期限

编码前保留 v1 的 `count × 16` checked arithmetic、`MAX_BULK` 及原始块回复 room 检查。解码先验证头、checked `count × 16` 与 `MAX_BULK`，并向 `QueryBudget` 记入完整展开后样本内存，之后才分配结果 `Vec`；不能以压缩后的字节数替代保留内存成本。RESP 帧和 bulk 的既有上限继续生效。

解码还验证 ULEB128 长度与末组、合法 XOR 窗口、非零且不超过剩余样本数的 run、精确样本数和 payload EOF。长 run 按展开样本数每最多 1,024 条检查期限。编码、解码、网络、排队和每次回退共享原来的绝对截止时间；这是协作式期限检查，不是对任意单条 CPU 指令或旧 peer Lua 执行的硬中断保证。

## 版本协作与回退

每次尝试独占一个新 TCP 连接，保留原 AUTH、非零逻辑数据库 SELECT，以及 ACL GETUSER 与查询处于同一 MULTI/EXEC 的边界。重试不会重新获得五秒预算。

| 实际回复 | 后续行为 | 总连接数 |
|---|---|---:|
| v2 成功 | 按 v2 严格解析 | 1 |
| v2 命令在队列或直达命令阶段不存在 | 新连接执行原 Lua 兼容请求 | 2 |
| v2 明确返回 `NAZOTS_UNSUPPORTED` | 新连接尝试 v1，成功则按原 v1 解析 | 2 |
| v1 也明确不支持，或在队列/直达命令阶段不存在 | 再开一个连接执行原 Lua 兼容请求 | 3 |
| capability disabled、ACL、SELECT、CLUSTERDOWN、超时、畸形回复、版本标记不匹配或普通执行错误 | 原样失败，不再回退 | 不额外连接 |

EXEC 内的未知命令外观或通用 `ERR command not supported in MULTI` 属于执行错误；这里仍只识别精确的 `NAZOTS_UNSUPPORTED` 版本回复。旧 coordinator 发 v1 到新 peer 仍得到原 v1 回复，不需要知道新 codec。旧 Lua peer 的路径仍只有两次连接；精度不足的旧 LATEST 仍明确失败，不能静默近似。

## 当前验证状态

新增/适配的测试覆盖 v1 原始块逐字 oracle、v2 短块回用原始表示、任意样本 bits、双版本 EXEC 的正序/逆序/多列 COUNT、保留过期贡献的 LATEST，以及真实 TCP fixture 的新连接、DB7、版本回退、终止错误和同一绝对期限。codec 的独立测试覆盖往返、格式反例和预算边界；这些是待运行的 Rust 测试，不是已经通过的运行证据。

本地只进行了源码审查、`rustfmt` 与 diff 空白检查；没有编译、启动服务或执行新性能负载。下一步由冻结源码的 CI 检查编译、正确性及故障门，再按事前固定的真实嵌入式/TCP实验比较吞吐、P99、CPU、内存和双向字节数。目前没有本候选的编译通过、性能改善或帕累托最优结论。
