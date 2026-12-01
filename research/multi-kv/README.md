# 20901 · 有界网络多键命令

C 的产品分支从 #76 的 ce961375 引入 #79 的 0d1eb179、8622c556 和 4ed294ef，得到独立基线 87f0b506。MGET 源码 569d3af3；86e450b6 只冻结源码身份。根 Cargo.lock 仍为 SHA-256 9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02。已用 Git 核对 87f0b506 与 F 后续 [Draft #81 的 89df60b5](https://github.com/nazozero/nazo-state/pull/81) 的 src、crates、Cargo.toml、Cargo.lock 和 acceptance 内容相同。测量保留各自的 commit 和实际 ELF 身份；U/V 对 #76 的裁决仍归 ce961375。

| RESP2 命令 | 上游合同与本候选范围 | 决定 |
|---|---|---|
| MGET | 对同一时刻可见的字节值，按参数顺序返回数组。重复键保留各自位置，缺失和过期返回 nil，空串是零长度 bulk，读取保留 TTL。候选只提供 String 类型，单次 1–63 个位置、每值 ≤512 KiB、整条编码 ≤1,052,672 B；越界返回一条错误。上游还能对其他数据类型返回 nil。 | 交付两个模式下的限定实现。 |
| MSET | 两份上游实现均要求完整键值对，重复键最后一个值生效，成功覆盖清 TTL，部分参数非法时不写入。现有协议资源上限能表示至多 31 对；需要一次发布与一个可恢复事务边界。 | 命令仍未实现，服务返回 unknown command。 |
| DEL key ... | 上游返回实际删除键数，重复键计一次，缺失及逻辑过期计零。Nazo 已有的单键 Sync 删除还有旧 WAL 和物理过期记录的处理义务。 | 延续单键 DEL。多键返回参数错误，保留全部键。 |

命令分发把借用键切片交给现有 read_many_dyn。重复键映射、分片顺序、共用的 TTL 观察时间均由核心维护。回复编码借用原值，只将载荷写入连接输出缓冲；长度检查发生在写数组头之前。发送发生在读锁释放之后。输出积压沿用停止执行该连接后续输入的合同。一个数组可以让既有 32 KiB 输出批再增加最多一个完整回复，Vec 实际容量和内核 socket 队列独立于该编码上限。[服务源码](https://github.com/nazozero/nazo-state/blob/569d3af3accc79f5dab7edb7f7f10b6504cebc5c/crates/nazo-state-server/src/engine.rs#L609) · [RESP 编码](https://github.com/nazozero/nazo-state/blob/569d3af3accc79f5dab7edb7f7f10b6504cebc5c/crates/nazo-state-server/src/resp.rs#L168)

## 正确性和恢复

- Redis 8.12.0、Valkey 9.2.1 的源码、各自官方 CLI 和 redis-py 6.4.0 构成参照。两款 CLI 与 redis-py 的 RESP2 控制通过。候选 Memory 与 Sync 均通过精确大小边界、分片、超限后下一条回复对齐、半关、慢读和同期限快照。Sync 的已确认值经 SIGKILL 冷开仍正确，原只读操作未改变 WAL 字节。真实 fdatasync 后注入 EIO，首条失败后连接的读与写后缀均受抑制。[逐项差分、原始状态和命令](clients/README.md)
- 与原生双键事务竞争时，三轮 Memory 的 4,009,603 份和 Sync 的 33,728 份服务 MGET 回复都属于一个完整世代，每轮 Sync 冷开仍为完整终态。这是并发原子读取试验；网络 MSET 没有参与。[竞争探针与数据](snapshot/README.md)
- 逐键调用在第二帧 ENOSPC 或两键之间 SIGKILL 时均可恢复出半套状态。编译时定长的公开事务能保证原子性，但在受控 Memory/Sync 双模式 ELF 中，单一 arity 和 1–63 arity 的 .text 分别为 315,742 和 2,253,150 B。每个 arity 实际执行过。给运行时请求填充无关键会增加额外查找及锁域。现有单键 DEL 即使可见计数为零，也能清理过期驻留值并留下删除记录；以 Keep 跳过会改变 WAL 及驻留状态。[原生反例与实际 ELF 计数](write-boundary/)

下一步的最小核心需求是**按运行时给出的有界、互异键，一次原子替换或删除**。服务负责 MSET 重复键最后值与 DEL 去重计数；核心负责统一可见时刻、锁顺序、一次原有记录、同步后发布，以及故障后的对象生命周期。对接口采用和整合由 F 独立审查。这条结论没有引入通用网络事务，也未解决 #78 的通用独占资源恢复限制。

[独立 Issue](https://github.com/nazozero/nazo-state/issues/80) · [服务源码资格 CI](https://github.com/nazozero/nazo-state/actions/runs/46707935745)

## 实际网络成本

下表是 Memory 部署、4 连接、Pipeline 1、8,192 键，各轮先取 Nazo / 对照再取五对中位。CPU/op、RSS、PSS 统计客户端与服务端总量。吞吐按 MGET 请求计；P95、P99、P99.9 是独立计时进程验证完整数组的 TCP 往返。每轮 100,000 条命令，第一位置命中，其余包含命中、缺失及重复位置。六百万条 MGET 共验证三千万个输出位置。

| 负载 | 对照 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | P99.9 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 2 键，64 B | Redis | 1.085 | 0.947 | 0.677 | 0.645 | 1.168 | 1.003 | 0.953 |
| 2 键，64 B | Valkey | 1.098 | 0.937 | 0.724 | 0.695 | 1.148 | 0.991 | 0.941 |
| 8 键，4 KiB | Redis | 1.110 | 0.935 | 0.890 | 0.890 | 1.068 | 0.918 | 0.916 |
| 8 键，4 KiB | Valkey | 1.120 | 0.925 | 0.897 | 0.897 | 1.061 | 0.915 | 0.861 |

最明确的不利项是 P95。2 键 64 B 时，Nazo 为 60.927 µs，Redis 为 52.223 µs，Valkey 为 53.407 µs。8 键 4 KiB 时三者分别为 85.119、79.679、79.679 µs。P99.9 与 P95 的排序相反；现有数据不能将其归因于缓存、调度或单个系统调用。

96 个普通路径进程覆盖 GET、覆盖 SET、EXISTS 和四连接 GET Pipeline32，六对七项中位均在预设线内；个别不利轮已保留。这里只报告闭环 Memory 读的性能；Sync 故障与重开有独立的正确性证据。[绝对指标、服务端和客户端拆分、每轮范围与复现](performance/)
