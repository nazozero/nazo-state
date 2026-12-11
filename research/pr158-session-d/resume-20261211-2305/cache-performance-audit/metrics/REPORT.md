# 会话 D：公开 Lua 缓存算法实验的独立结果解释

## 决策

**拒绝将本次冻结候选作为普遍性能优化采用。没有从这份证据中确认可安全采用的工作负载子集。** 这是对 `4d6bb451… → 8124bbfc…`、本次完整功能集合及 O3 / LTO off / CGU 128 构建的性能采用结论。它不是对所有常数时间 LRU 实现的否定，也不预测 A 当前原生 ThinLTO / debug 1 / CGU 1 构建的结果。

正确性与证据验收通过；性能采用未通过。原实验实际完成 **384 个 AA 臂观测及 384 个 AB 臂观测**，共 32 个逻辑格、每格六个配对，每对两臂。全部原 AA 数值门通过后才开始 AB。独立数值读者执行 38,104,560 项检查，来源读者执行 12,075 项检查，均为 `verified`、零 findings。`verified` 表示证据符合冻结协议，并不表示候选更快。[E1–E3]

32 格中，21 格吞吐配对中位数下降，10 格六对全部较慢；没有任何一格六对全部较快。18 格总 CPU/命令上升，19 格 P99 上升。最重要的反例是根本没有调用 Lua 的 Embedded GET：吞吐下降 4.82%，总 CPU/命令上升 5.06%，六对全部较慢；在 COMMAND 目录初始化后仍有同向回退。没有必要用异质工作负载的平均分抵消这些反例，也不能用未归因的驻留内存差异抵消回退。[E1,E4]

本轮没有重新运行原实验，没有丢弃不利配对，没有用 AA 数值校正 AB，没有改变原阈值。新增解释文件只读取已经由两个独立读者核验的结果小包，并保留全部六配对及阶段账。原编译失败与本次成功运行分别留存。

## 固定来源及可复现材料

| 项目 | 固定身份 |
|---|---|
| 原性能运行 | [48822051283](https://github.com/nazozero/nazo-state/actions/runs/48822051283)，研究工具 head `8296a96a765ca69299c813faebf34803cc509bbe` |
| 原 artifact | `16550469184`，`public-cache-full-feature-lifecycle`，147,954,394 bytes |
| 原 ZIP SHA256 | `88cb4354d19060352ec12dee69d09eb595194b166c62ca5b3561fb5d15cea6b6` |
| 独立审计运行 | [48845204374](https://github.com/nazozero/nazo-state/actions/runs/48845204374)，审计工具 head `3ed5dfba018649a36a9e7429c6ec576de583d913` |
| 被测 parent | `4d6bb451020e2b528fca8f189ef9521b7769dbc0`，tree `d8fa67b5f8f42cc9724851ee09dbcce9b0e649d9` |
| 被测 candidate | `8124bbfc6b86cfdf2805830d7426dea6e433e506`，tree `8746b910ac032acfaf72ecd4b95f4317de016997` |
| 产品底稿 | parent `c390072ffdecf14382b3b8bde7f8c5929cbe1e28`；candidate `f53b5e707364a9604fe66acdcb6dd2fc0e25a54f` |
| 协议 canonical SHA256 | `8214cb5551c39f599a509ff8abdbb11defad5a13ac0396c9b6cb8a5fe4b4db76` |
| 原 manifest SHA256 | `cb1c3229ee1df27ef36aa445af6fc2b0840e5ee4cd4f7d7d48b4635d318f286a` |

原构建实际使用 O3、LTO off、CGU 128、debug 0、`CARGO_INCREMENTAL=0`。Rustc 记录的 server feature 名称为 `default, probabilistic, sentinel, timeseries, vector`；冻结源码中的既有 Lua、JSON、search、cluster、replication 等完整能力也在该源码构建内。不能把这个旧版特征结构称为后来能力拆分源码的 `--all-features`，也不能与新 on-demand 研究的原生 release 构建混为一体。[E2,E3]

两臂分别实际执行 Embedded 和 TCP 两个公共缓存 exact，共四次，均先于测量。来源读者将全部 768 个外层 row 与实际 driver stdout、命令、退出状态和文件身份绑定；两面板合计核验 96 次 Embedded 正常持久化重开、96 次 TCP 正常持久化重开，以及 384 个主 TCP 服务的正常关闭。六个 server / driver / startup ELF 本体已独立重哈希。**公共 oracle ELF 本体和 runtime rlib 本体未被原包保留**；它们的构建身份、原日志和记录哈希已检查，不能称这些缺失本体也被重新哈希。正常 ACK 后的关闭 / 重开不等同于崩溃或断电实验。[E2]

解释交付包括：

- [all-32-cases.csv](all-32-cases.csv)：32 格全部 AA / AB 六配对、原门、两种先后顺序分层、阶段和全生命周期主指标、PSS 与样本缓冲信息。
- [phase-costs.csv](phase-costs.csv)：284 个 AB 格内阶段的 wall、唯一进程 CPU、目标 CPU、命令数、观察缓冲及 driver / server RSS、PSS、线程数摘要。原小包保留每个阶段的逐臂数据。
- [derived-findings.json](derived-findings.json)：普通负控、history、3584 / 3585、分类型尾样本和顺序分层的全部关键配对值。
- [interpretation-receipt.json](interpretation-receipt.json)：原件哈希、独立检查数、判断边界及本组小文件身份。
- [interpret_cache.py](interpret_cache.py)：只用 Python 标准库从独立审计小包派生这些表，不导入 producer analyzer，也不重跑产品。

## 全部 32 格

每个百分比均为 **六个同一 block 内 candidate / parent 比值的中位数减一**，不是“两臂中位数相除”，也不是不同格之间的加权平均。吞吐正数较好；CPU 和 P99 正数较差。更快配对保留六对中的真实计数，不假设它们是统计独立同分布样本，不据此给出置信区间。

“总 CPU”在 Embedded 中只计 driver 这个唯一进程，在 TCP 中计 driver + server；“目标 CPU”分别为 Embedded driver 或 TCP server。末列是等待回收的整族子进程 CPU / 主测量 ACK，含启动、准备、关闭、重开等摊销成本；**绝不再加上内层 CPU**，也不把它称为纯缓存 CPU。Python collector 的 CPU 另有记录，不与这些计数重复相加。[E1,E4]

| 路径 | 模式 | 工作负载 | 吞吐 Δ% | 总 CPU/命令 Δ% | 目标 CPU/命令 Δ% | P99 Δ% | 吞吐更快配对 | 全族 CPU/测量 ACK Δ% |
|---|---|---|---:|---:|---:|---:|---:|---:|
| embedded | memory | get | -4.82 | +5.06 | +5.06 | +0.98 | 0/6 | +4.86 |
| embedded | memory | get_catalog | -4.40 | +4.60 | +4.60 | +2.56 | 0/6 | +4.40 |
| embedded | memory | pinned4 | +0.12 | -0.12 | -0.12 | +0.83 | 4/6 | -0.12 |
| embedded | memory | pinned3584 | +0.20 | -0.20 | -0.20 | +0.11 | 4/6 | -0.25 |
| embedded | memory | pinned3585 | +0.30 | -0.30 | -0.30 | -0.48 | 4/6 | -0.26 |
| embedded | memory | mixed | +0.64 | -0.64 | -0.64 | -1.04 | 4/6 | -0.61 |
| embedded | memory | hot | -0.15 | +0.15 | +0.15 | -0.03 | 2/6 | +0.13 |
| embedded | memory | round_robin | -0.14 | +0.14 | +0.14 | -0.14 | 3/6 | +0.13 |
| embedded | memory | skew | +0.96 | -0.95 | -0.95 | -2.46 | 5/6 | -0.93 |
| embedded | memory | probe | -0.06 | +0.06 | +0.06 | -0.18 | 3/6 | +0.04 |
| embedded | memory | unique | -1.98 | +2.03 | +2.03 | +1.44 | 0/6 | +2.03 |
| embedded | memory | history | +0.22 | -0.22 | -0.22 | +0.19 | 4/6 | -0.11 |
| tcp | memory | get | -0.09 | -0.33 | -0.43 | -0.14 | 3/6 | -0.33 |
| tcp | memory | get_catalog | -0.28 | +0.39 | +0.59 | -0.73 | 1/6 | +0.39 |
| tcp | memory | pinned4 | -0.18 | +0.16 | +0.22 | +1.75 | 2/6 | +0.15 |
| tcp | memory | pinned3584 | +0.20 | -0.20 | -0.15 | +0.43 | 5/6 | -0.21 |
| tcp | memory | pinned3585 | -0.47 | +0.50 | +0.48 | +0.38 | 0/6 | +0.48 |
| tcp | memory | mixed | -0.91 | +0.78 | +0.78 | +1.35 | 0/6 | +0.83 |
| tcp | memory | hot | +0.14 | -0.22 | -0.29 | -0.46 | 4/6 | -0.19 |
| tcp | memory | round_robin | -1.55 | +1.47 | +1.52 | +1.32 | 0/6 | +1.53 |
| tcp | memory | skew | -0.11 | -0.04 | -0.02 | +0.66 | 1/6 | -0.02 |
| tcp | memory | probe | -0.98 | +1.00 | +0.97 | +1.19 | 0/6 | +1.02 |
| tcp | memory | unique | -1.70 | +1.42 | +1.45 | +1.83 | 0/6 | +1.42 |
| tcp | memory | history | -0.21 | +0.17 | +0.16 | -0.51 | 1/6 | +0.24 |
| embedded | write | mixed | +0.01 | -0.01 | -0.01 | +0.58 | 3/6 | -0.04 |
| embedded | write | unique | -1.91 | +1.94 | +1.94 | +1.97 | 0/6 | +1.94 |
| tcp | write | mixed | -2.87 | +2.02 | +1.89 | +5.19 | 0/6 | +1.99 |
| tcp | write | unique | +1.11 | -0.14 | +0.13 | -1.63 | 4/6 | -0.15 |
| embedded | sync | mixed | -0.34 | -0.37 | -0.37 | +4.88 | 2/6 | -0.40 |
| embedded | sync | unique | -1.20 | +1.40 | +1.40 | -3.94 | 1/6 | +1.40 |
| tcp | sync | mixed | +0.60 | -0.30 | -0.23 | -5.62 | 4/6 | -0.32 |
| tcp | sync | unique | -1.48 | +1.23 | +1.09 | +2.76 | 1/6 | +1.21 |

### 负结果与保留的正结果

普通 Embedded GET 与 GET_catalog 的六个吞吐比值分别为：

| 格 | 六对 candidate / parent 吞吐比值，按 block 顺序 |
|---|---|
| GET | 0.946919、0.950609、0.943598、0.953047、0.958164、0.958096 |
| GET_catalog | 0.941846、0.946475、0.962925、0.953942、0.958146、0.961656 |

这两格的全部 AB 比值均低于各自六个 AA 比值的范围。这个观察加强了保留负结果的理由，但仍不是独立重复实验或显著性检验。全生命周期子进程 CPU / 测量 ACK 分别上升 4.86% 和 4.40%；因此没有在准备、关闭或重开阶段观察到足以逆转这两个负结果的补偿。[E1,E4]

Lua churn 也出现跨路径反例：Memory unique 的 Embedded 吞吐下降 1.98%、TCP 下降 1.70%，Write unique 的 Embedded 下降 1.91%，三格各六对全部较慢。TCP Memory round_robin、mixed、probe，TCP Memory pinned3585，以及 TCP Write mixed 也各六对全部较慢。后者吞吐下降 2.87%、总 CPU 增加 2.02%、P99 增加 5.19%。这些负结果均保留，不能只展示 hit 或 skew 中较有利的格。[E1,E4]

正结果同样保留：Embedded Memory skew 的吞吐 +0.96%、总 CPU −0.95%、P99 −2.46%，五对吞吐较快；Embedded Memory mixed 为 +0.64%、−0.64%、−1.04%，四对较快。TCP Write unique 吞吐 +1.11%，但总 CPU 仅 −0.14%、目标 CPU +0.13%，四对较快。TCP Sync mixed 的吞吐 +0.60%、总 CPU −0.30%、P99 −5.62%，四对较快。这些是具体格的观测，尚不足以在完整链路、顺序和其他路径反例存在时批准一套工作负载选择器或声称一般收益。[E1,E4]

大多数 pinned / hot 格的吞吐变化在 ±0.5% 附近。单凭这些微小差值，没有证据说明消除了这条约数百微秒 Lua 公共命令链上的主要成本。Embedded Memory 的典型预加载命中 CPU/命令约 329–342 μs，TCP 目标 CPU/命令约 419–424 μs。缓存查找只是其中一段；编译 / 准备、解释执行和原生 INCR 等成本仍在。**“有限 500 项线性查找可能不是整链瓶颈”是与结果相容的推论，不是由 profiler 量出的分项占比。**[E1,E3]

## 源码归因：改变了什么，普通 GET 反例说明什么

冻结 parent → candidate 的完整差异只有 `script.rs`、新增 `script/cache.rs`、设计文档和 manifest。`session.rs` 与 `session/route.rs` 原字节相同；`Prepared` 定义至文件末尾的 13,205 bytes 也完全相同，SHA256 为 `7045a4a90018eaa01b48964f148d0f9efee735faa96b5ed0ed339f8bdc6d7cea`。独立只读证明保存在 [source-attribution.json](source-attribution.json)。[E2,E5]

旧缓存用 `HashMap<String, Arc<[u8]>>` 和至多 500 项的 `VecDeque<String>` 维护精确 recency；候选用可复用的至多 500 个双向链接槽、紧凑 digest 与槽号，得到常数时间的链接更新。它仍是纯 Rust、同样的源字节所有权与公共语义；没有加入新 VM、编译程序缓存或持久化绕路。它也没有叠加另一个研究中的 EVALSHA 身份复用优化。[E3,E5]

GET 在原有短命令分类中直接走 `Route::Native`；只有脚本路由进入 `script::run`。缓存 lookup / remember 入口依然来自 SCRIPT LOAD 或 EVAL / EVALSHA 准备。**普通 GET 没有新增缓存调用。** 所以普通负控表明的是“该完整链接构建与同源驱动组合下观察到回退”，不能反推“GET 开始做 Lua 缓存操作”。现有证据也没有定位回退究竟来自代码布局、编译器优化、测试驱动与产品代码的链接交互，还是其他执行层差异；不能任选一种解释当作结论。[E5]

Embedded GET 记录的请求均值约从 713 ns 变为 721 ns，而测量阶段完整 CPU/ACK 约从 1,075 ns 变为 1,127 ns。两者覆盖不同成本、使用不同计时来源，不能直接相减归因。旧缓存驱动在 Embedded 也构造了实际不发送的 RESP wire，并执行回复验证与样本记录；两臂驱动源码相同，这些成本在阶段及全生命周期 CPU 中保留。因此这不是一个隔离缓存指令成本的微基准，且不应为改善结果而事后扣除这部分成本。[E1,E3]

## 内存：布局收益与驻留观测不能相互替代

设计中的布局证据仍然有效：相关 map tuple 的静态大小从 40 降至 32 bytes，recency 节点仍为 24 bytes，并消除了旧队列每个活跃条目的 40-byte SHA 文本堆对象。Cache 头部仍为 80 bytes；默认缓存没有预分配容量，recency 已初始化槽至多 500 个。它解释了为什么这个方向值得研究，但没有给出整个进程 RSS/PSS 必然下降的定理。32-bit 布局也不在本轮验收范围内。[E3]

全部 **192 个 AB 配对的 measure 样本 Vec 容量相等**。然而相等容量不代表两臂实际初始化并触达了同样多的页。Embedded GET 的两臂 measure 容量均为 81,920,000 bytes；较慢的候选在每个窗口少完成约 19.4–26.5 万条命令。按驱动中每条 16-byte 样本记录，仅已写样本数的差距约为每对 3.0–4.1 MiB。这与该格 target PSS 配对中位数下降 **3,392.5 KiB** 处于同一量级。GET_catalog 对应的 PSS 差为 **−3,136 KiB**，也存在同方向的样本初始化数量差。[E1,E4]

这个计算只是归因限制，不是对每个驻留页来源的证明；不得把估计样本字节从 PSS 中扣掉再产生一个“修正缓存 RAM 收益”。特别是这些普通命令没有进入脚本缓存，不能将整段约 3 MiB 的差值宣称为缓存节省。TCP target 是独立 server，避免了把客户端样本缓冲直接记成目标内存，但仍有 allocator、连接、原生存储、页共享和基线差异，不能视为私有 cache byte counter。[E4,E5]

其余格的测量末端 target PSS 配对中位差主要落在几百 KiB 内，方向混合。报告同时保留两臂原始 PSS、六配对差值、从 open 至该阶段的进程内变化、以及所有已采快照的最大值。**最大已采快照不是连续监控得到的真正峰值，更不是私有缓存容量。** 这些材料没有证明系统性的进程内存下降，因而没有证据用内存 Pareto 收益抵消吞吐或 CPU 回退。[E1,E4]

## 历史高水位、FLUSH 与回收

history 先执行 500 次 EVAL 填充，再 LOAD 同一批 500 个源使其固定，随后两批各 500 次不同源 EVAL 形成 refill 与 eviction 历史；接着 `SCRIPT FLUSH SYNC`，验证旧 hash 不再存在，空闲 500 ms，再 EVAL 新源 reseed，最后测热 EVALSHA。所有阶段的命令、CPU、wall、内存和缓冲均留在账中；没有删去建表或清理成本。[E1,E3,E4]

两路径各 12 个 AB 臂观测中，**FLUSH 后至 500 ms idle 结束的 target PSS 变化全部为 0 KiB**。清空后的公开语义正确，这不代表 allocator 必须立刻将物理页还给操作系统；没有 PSS 下降也不证明缓存清空失败或存在泄漏。本轮没有连续长期回收追踪或 allocator trim 实验，不能声称解决了历史高水位驻留问题。[E1,E4]

| history 指标 | Embedded Memory | TCP Memory |
|---|---:|---:|
| 主测吞吐配对变化 | +0.22% | −0.21% |
| 主测目标 PSS 配对中位差 | +104.5 KiB | −36.5 KiB |
| `measure − open` 进程内 PSS 增量的配对中位差 | −26 KiB | +150 KiB |
| FLUSH→idle 的每臂 PSS 差 | 12/12 均为 0 KiB | 12/12 均为 0 KiB |

TCP 的原始末端差 −36.5 KiB 与进程内增长差 +150 KiB 同时成立，因为两臂起点不同、而且“配对差的中位数”不满足任意跨列相减。这正是不能只挑末端 PSS 做缓存归因的例子。原始量和进程内变化均保留，任何一项都不被当作扣除基线后的产品评分。[E4]

一个有利的阶段观察是 Embedded history FLUSH 阶段（两条公开命令）的唯一 CPU 配对中位比约 −13.8%，wall 也约 −13.8%；其两臂 CPU 中位数约 129.36 μs 和 104.08 μs，但只有四对 CPU 较低。TCP 同阶段 CPU 中位比约 −3.0%，三对较低。它可能是值得保留的清理路径线索，不能外推为整链收益，更没有足够样本声称该清理阶段 P99 改善。[E1,E4]

## COMMAND 目录与 3584 / 3585 公共工作集

GET_catalog 单独在准备阶段执行 COMMAND 目录请求，其成本、回复检查与观察缓冲都被记录，随后仍测普通 GET。Embedded 吞吐 −4.40%、CPU +4.60%、六对全部较慢；TCP 为 −0.28%、+0.39%。这个负控没有为候选证明“目录初始化以后普通路径免费”，也没有把 COMMAND 的一次性成本藏在外部。[E1,E3,E4]

3584 / 3585 是冻结协议中探查可能扩容边界的**公开工作集大小**。没有观测私有 HashMap capacity，不能把这两个数直接当作已经证实的实际扩容事件。不同格是在计划中的不同位置运行，不是一个实例在相邻两次插入时的配对反事实。[E3,E4]

| 路径 / 工作集 | 吞吐 Δ | 目标 preload CPU 配对 Δ | measure PSS 配对中位差 | 同格 AA PSS 配对差范围 |
|---|---:|---:|---:|---:|
| Embedded / 3584 | +0.20% | 约 −0.20% | +167.5 KiB | −579 至 +232 KiB |
| Embedded / 3585 | +0.30% | 约 −0.02% | −235 KiB | −663 至 +179 KiB |
| TCP / 3584 | +0.20% | 约 +0.06% | +233 KiB | −376 至 +1,492 KiB |
| TCP / 3585 | −0.47% | 约 −0.03% | −163 KiB | −337 至 +2,008 KiB |

preload 都是真实逐条 SCRIPT LOAD。它们没有 evictable recency 节点，主要检验 map / 源表示及大 pinned 集的完整链路，不能当作 500 项 LRU 命中更新的直接证明。preload 总目标 CPU 约为 Embedded 0.93 s、TCP 1.02 s；测量中的微小正负值没有揭示可靠的扩容成本消除或普遍 PSS 收益。TCP 3585 的六个吞吐配对全部较慢，这个反例同样保留。[E1,E3,E4]

## 顺序、尾样本与其他推断边界

原 AA 门是每格全部六配对的四个中位比：吞吐、总 CPU、目标 CPU 需在 [0.95, 1.05]，P99 需在 [0.85, 1.15]。32 格全部通过。报告另作后验的先后顺序分层，32×4×2 共 256 个分层中位值中有一个超出对应原范围：Embedded Sync unique 的 parent-first P99 比为 **0.834668**；peer-first 为 **0.937738**。这不是原协议的拒收门，不能事后改写 AA 判定，也不能据此重跑原样本。[E1,E4]

这项观察限制了对该格 AB P99 −3.94% 的解释：其吞吐仍下降 1.20%，五对较慢，不能用一个顺序敏感尾数值宣布成功。全表保留两种先后顺序的三个配对中位比、全部六比值和原总门。即使分层未越界，也不等于证明没有顺序影响或宿主调度噪声；本轮没有给其归因。

所有主 measure 直方图满足至少 10,000 个样本，且独立逐频数、计数、nearest-rank 和实测时钟检查通过。但总样本足够不代表每种子命令的尾样本足够：

| probe 路径 / 子种类 | 每臂实际样本范围 | 达到 10,000 的 AB 臂数 |
|---|---:|---:|
| Embedded eval / evalsha / exists_miss | 7,215–7,368 | 0/12 |
| Embedded exists_hit | 7,214–7,367 | 0/12 |
| Embedded evalsha_miss | 14,429–14,735 | 12/12 |
| TCP eval / evalsha / exists_miss | 4,828–4,991 | 0/12 |
| TCP exists_hit | 4,827–4,990 | 0/12 |
| TCP evalsha_miss | 9,655–9,981 | 0/12 |

不足 floor 的分类型 P99 只能描述，不能作为尾延迟改善的量化验收。cold 单次、warmup 32 次，以及最多 3,585 次 preload 或 500 次 history 子阶段也不能产生充分采样的首次使用 P99。旧缓存工具名为 `cold` 的阶段是**该工作负载的第一次命令**，发生在 setup / preload / history 等准备之后，很多格已经执行过 Lua；它不是一个独立冷 VM 首次启用实验。[E1,E3,E4]

阶段记录只有各自 wall 和 CPU 前后账，未提供全部绝对阶段起止时刻；解释器不会补造不存在的绝对时间线。外层命令及面板的真实时序足以验证全部 AA 和其分析先于 AB，但不能因此扩展阶段时钟的精度或可观察范围。[E1,E2]

## 交给 A 的采用边界

本候选保持正确语义，完成了公开协议、回复、nonce / counter 连续性与正常持久化重开验收；可保留精确 O(1) recency 和静态布局研究作为后续设计输入。然而，本次完整构建在未使用 Lua 的 Embedded 路径和多个 Lua / TCP / 持久化格中留下重复负结果，现有正结果与内存观察没有形成帕累托改善证据。因此本轮应保存结果并停止以“普遍性能提升”为理由推进这版候选。

没有依据从同一结果集事后挑选 pinned、skew 或某个持久化模式做自动切换。若将来在 A 原生编译配置或新的整合版本重新提出采用，应当是新冻结源码、事前明确的独立假设及隔离验证；本轮不要求为了挽回结论追加选择性重测。最终集成仍由 A 决定，本报告不合并 PR。

## 证据索引

- **E1**：独立审计 artifact 中 `metrics/receipt.json` 与 `metrics/summary.json`。原 summary 为 23,807,416 bytes，SHA256 `c83335c14952a0d9e149307f5a5acd2d90ceebd6c9a552e420495d882b244a07`。它保留每格六配对、全部原阶段 CPU / wall / 内存 / 样本账及主指标；不复制进本解释目录。
- **E2**：同次 artifact 的 `source/receipt.json`，SHA256 `06343fba727ec5d9c4e983638917b669381dd68661dfd8fbd0f639e3b0abf1d1`。覆盖 native Git、工具和协议原字节、实际命令与 stdout、ELF、公共 exact、正常重开及缺失本体边界。
- **E3**：[冻结协议](https://github.com/nazozero/nazo-state/blob/8296a96a765ca69299c813faebf34803cc509bbe/tools/redis_compat/cache_protocol.json)、同 head 的缓存驱动与 [缓存设计说明](https://github.com/nazozero/nazo-state/blob/8124bbfc6b86cfdf2805830d7426dea6e433e506/docs/convergence/lua-cache-lru-design.md)。采用 native Git 读取；没有重新编译或运行。
- **E4**：本目录 `all-32-cases.csv`、`phase-costs.csv`、`derived-findings.json`，由 `interpret_cache.py` 仅从 E1–E2 派生；全部输入和输出身份记录在 `interpretation-receipt.json`。
- **E5**：本目录 `source-attribution.json`，通过 native Git 比较冻结两树的实际生产差异、路由及 Prepared 原字节。源码归因不替代性能机制剖析。
