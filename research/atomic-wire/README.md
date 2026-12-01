# MSET、多键 DEL 的服务接入合同

独立源码从 F 的 [Draft #81](https://github.com/nazozero/nazo-state/pull/81) 引入 [MGET](https://github.com/nazozero/nazo-state/commit/569d3af3accc79f5dab7edb7f7f10b6504cebc5c)。组合基线为 5dbc22cd578c70971c2499f60a16648e2ecfaa9a。与 #80 的 src、crates、两把 Cargo.lock 和验收工具已用 Git 比较。#76、#81 的既有验收仍用各自 SHA。

| 输入或事件 | 预期可观察结果 |
|---|---|
| MSET 的键值对完整 | 同一次提交替换全部键。重复键最后的值生效，清除这些键的原 TTL。回复一条 +OK。空键、空值和任意二进制字节合法。 |
| MSET 缺少值 | 拒绝整条命令，已存在和缺失的键均保持原状，后续合法帧可继续。 |
| 多键 DEL | 同一可见时刻的不同活键各计一次。不存在或逻辑过期的键不增加返回数，过期驻留项仍须实际删除，保留当前强同步模式的墓碑语义。 |
| 请求资源 | 原解析器总参数上限 64、单 bulk 512 KiB、整帧 1 MiB + 4 KiB。故 MSET 最多 31 对、DEL 最多 63 个参数键，重复键同样占输入位置。输入超过帧/数量/单值上限保持协议错误及连接关闭。 |
| 原子性 | 并发 MGET 只能看到整套旧世代或新世代。成功 Sync ACK 后重开必须恢复整笔。真实同步成功但报告 EIO 的请求没有成功 ACK，可能整笔恢复。故障及断连都不能令事务半套恢复。持久错误后的同连接命令后缀必须抑制。 |
| 普通命令和部署 | 单键 DEL 保留原调用路径。保留 MGET、GET、SET、EXISTS、官方 CLI --pipe 的连接顺序、读取预算、回复背压。Memory 与 Sync / AOF 按实际保证分列，不把 TCP 或 AOF 结果当作原生核心指标。 |

[F 的原生接口和工程边界](https://github.com/nazozero/nazo-state/issues/80#issuecomment-7320242795)包括实际键集合、排序一致的锁和一次原事务记录。C 负责在接口通过独立正确性门后接入和验证。仓库里已有逐键提交的失败收据：键间 SIGKILL 或第二帧写入失败可留下部分状态；按长度展开所有定长事务使试验 ELF 多出 1,937,408 B 的 .text。[独立反例](https://github.com/nazozero/nazo-state/tree/9725175a4801e068e0dda012d093092887984478/research/multi-kv/write-boundary)

[可见性和期限计数的真实上游控制](visibility/README.md)

## 当前固定的依赖

F 于 [ed12cff7](https://github.com/nazozero/nazo-state/blob/ed12cff7f682729ae020bfb4974e022b6c8030c6/docs/convergence/21001/CONTRACT.md) 公开了夹具接口合同。两后端都接受拥有所有权的 Vec，键数上限 64（去重前）。replace_many_owned 处理末值与清 TTL，remove_many_owned 返回相异活键数并保留删除墓碑。去重及一次原子发布由核心承担，服务只负责合法性校验、拥有输入和协议响应。F 随后提供实现 c0e4b1f2，并在 #82 放行独立服务接入验证。C 的服务实现 726dd6b3 以该 SHA 为直接父，接入了两个后端的生产方法。

[#81 的实际组合性能](https://github.com/nazozero/nazo-state/pull/81#issuecomment-7320380831) 已有独立阻断。Memory GET64 全量计时吞吐、总 CPU、P95、P99 分别为 ce961375 的 0.8728、1.1198、1.1591、1.1125 倍；无逐笔计时吞吐为 1.0844 倍。后续分别报告直接父版本和对 ce961375 的累计测量，不能用不同分母抵消这个结果。

## 被测源码

[服务 726dd6b3](https://github.com/nazozero/nazo-state/commit/726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63) 只修改服务分发、后端适配以及对应测试。在进入核心前检查完整键值对；每条命令交给核心一次。在 Sync 返回成功后再形成协议成功回复。单键 DEL 沿用旧路径。[直接父和接口](https://github.com/nazozero/nazo-state/issues/82#issuecomment-7320588553) · [服务源码资格 CI](https://github.com/nazozero/nazo-state/actions/runs/46712566253)

[556fae46](https://github.com/nazozero/nazo-state/commit/556fae46c7b09687ffa3b601453de0dc793d1991) 仅更新完整源码清单。裸代码提交 726dd6b3 仍带其父清单，因此在该 SHA 直接运行旧清单检查会指出 4 个变更文件；这 4 个文件在清单提交与被测 ELF 来源完全相同。[被测身份](base-identity.json)

## 候选正确性

官方 Redis CLI、Valkey CLI 及 redis-py 6.4.0 都在 Memory 与 Sync 直接服务端验证。31 对 MSET、63 键 DEL、最后重复值、清 TTL、二进制/空值、非法半对、分片及流水线均有最终状态核对。超限拒绝整条请求。真实两个客户端 --pipe 仍得到正确业务回复数。[正式客户端及边界](clients/CANDIDATE.md)

三种故障分别作用于 MSET 与多键 DEL。向 /dev/full 实际请求写出得到 ENOSPC 注入到 WAL 载荷阶段，重开精确截断不完整的 20 B 头，两键全部保留旧态。实际 fdatasync 完成后向进程返回 EIO，六格中的两次该类故障都恢复完整的未确认操作。停在同步入口 SIGKILL 的两次进程崩溃也观察到整笔新态，不能据此证明设备掉电或未确认写必然恢复。持久故障后同连接的读写后缀均未执行。已确认操作跨重开保持完整。[全部故障、ACK 与重开](clients/CANDIDATE.md)

原生无扫除器夹具确认过期键在删除前物理驻留。Memory / Sync 的 resident_len 均从 2 降到 1 再到 0，计数分别是 0、1。WAL 的两个批次各含相异键的删除记录，重复项只产生一个墓碑。网络并发、等期限与实际发送积压分别有独立实测。[原生生命周期](clients/CANDIDATE.md) · [服务可见性及背压](visibility/README.md)

F 的最终原生资格为“功能通过，暂缓默认采用”。在 324 个独立原生 Memory 进程中，普通 GET 吞吐/CPU 为 0.8606/1.1627，尽管该观察程序 .text 逐字节相同；根因未定。运行时双键替换/删除相对等义静态事务的 CPU 为 1.2772/1.2878，分配分别 1→5、2→4，两组 CPU 都是 6/6 不利。64 键删除吞吐/CPU 为 1.2808/0.7783。ext4 Sync 双键删除 P99 为 1.1804 倍。服务网络对照使用不同分母，不能用来取消原生门。[F 的正式裁决与所有不利轮](https://github.com/nazozero/nazo-state/pull/83#issuecomment-7320855605)


## 正式网络性能

四连接、每次一个双键请求、64 B 值。吞吐以命令/s 计，CPU 和内存包括服务端与客户端。每格以五对独立进程先求 Nazo/竞品再取中位；P95/P99/P99.9 用独立计时进程的完整业务响应计算。MSET 改变已有值；DEL 使用初始 208,192 个键的有限集合，每个测量进程执行 100,000 条成功双键删除，确认回复为 2 且所有目标均为 nil。

| Memory 服务 | 对照 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | P99.9 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| MSET | Redis | 1.087 | 0.946 | 0.755 | 0.737 | 1.143 | 0.967 | 0.962 |
| MSET | Valkey | 1.105 | 0.939 | 0.811 | 0.801 | 1.133 | 0.988 | 0.997 |
| 多键 DEL | Redis | 1.097 | 0.939 | 1.078 | 1.085 | 1.160 | 0.948 | 0.943 |
| 多键 DEL | Valkey | 1.079 | 0.943 | 1.179 | 1.190 | 1.177 | 0.981 | 0.955 |

两项吞吐均较高、CPU/op 较低；四项 P95 都较差且五对全负。多键 DEL 的总内存高于两个对照，其服务 PSS 中位数为 41.88 MiB，Redis 35.23 MiB、Valkey 28.19 MiB，客户端 PSS 分别为 45.26、45.10、45.04 MiB。可以将大部分差额定位至服务进程，现有数据无法进一步分配给分配器或核心表布局。首个双键 DEL 候选生命周期与约 0.25 秒的初步汇总时间重叠，该轮保留。

直接父 c0e4b1f2 上，GET、SET、EXISTS、四连接 P32、双键 MGET、单键 DEL 的七项指标六对中位全部在既定线内。对 ce961375 的独立累计 GET64 无逐笔计时吞吐/总CPU 为 1.0025/0.9976，全量计时吞吐/总CPU 为 0.9941/1.0058，P95/P99/P99.9 为 1.0158/1.0124/1.0135。某轮 P99.9 为 1.1319。#81 的历史组合回退仍成立。

36 个独立持久化控制，Nazo Sync 与 Redis/Valkey AOF always 各三轮。在无并发的双键 MSET 或 DEL 上，各引擎 16 个命令对应 16 次真实 fdatasync；拆成 32 条单键命令时均为 32 次，全部可重开且 32 个键通过。拆分不具备等价原子性，此对照只解释实际同步数。

采用决定为保留限定功能候选、暂缓默认晋级。跨竞品的 P95、多键 DEL 的内存差额以及 F 原生门和 #81 组合回退都需保留。全部 228 个真实 TCP 进程和 36 个独立计数控制在 [复现与逐轮表](performance/)。
