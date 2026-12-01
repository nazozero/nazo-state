# #75 竞品执行路径与直接替代研究

**当前不能直接替代 Redis、Valkey 或全部 Kevy Embedded。** Nazo 的原生借用、局部更新和有限事务在嵌入场景成立。公平网络对照中，第一台的基础 64 B GET 吞吐为 Redis 的 0.919×、Valkey 的 0.974×；第二台为 0.813×、0.839×。两台与同桥接的 Kevy 各接近 1.00×。最直接的可消除成本是前端逐条回复发送。

[源码路径、成熟算法及分层边界](SOURCE.md) · [完整指标与逐轮配对](RESULTS.md) · [检查点](CHECKPOINT.md) · [Issue #75](https://github.com/nazozero/nazo-state/issues/75)

## 新因果证据

相同 Nazo 桥接 ELF 的运行时开关，在读入缓冲已经包含完整下一条 GET 时合并回复，达到 32 KiB 即刷新（追加一条完整回复后检查）。解析、执行、连接数、工作量、引擎、负载流、回复顺序及 socket 写接口一致。没有完整后续请求时立即调用 write_all。读到部分下一条时的及时回复有专门 oracle；接收碎片、二进制数据、nil、空串和批次顺序均核对。每个 GET 是独立操作。

| 第一台 64 B Pipeline4 | M 命令/s | 客户端+服务端 CPU ns/命令 | 批 P99.9 µs | 应用 write_all/命令 |
|---|---:|---:|---:|---:|
| 立即发送 | 0.416 | 4,668 | 100.67 | 1.00 |
| 合并发送 | 1.000 | 2,034 | 45.23 | 0.25 |
| 官方 Redis | 0.912 | 1,988 | 39.82 | 未计数 |
| 官方 Valkey | 0.860 | 2,068 | 41.17 | 未计数 |

合并相对立即发送的配对中位为吞吐 **2.407×**、CPU/op **0.435×**、批 P99.9 **0.449×**，各项 4/4 有利。两臂的单请求工作同为一次 write_all/命令，三项差值均跨 1.0。计数是应用 write_all 调用，内核可能短写、重试、拆段或合并 TCP 包。Redis/Valkey 源码提供机制对照，官方服务行与消融来自独立实验块，服务级比较还要覆盖同等能力和到达负载。

桥接只接收固定 16 B 键及 GET/SET/PING，仅监听 loopback，使用研究专用同步线程模型。官方服务使用完整解析/命令/客户端状态和单 I/O 线程。桥接 RSS/PSS 更低的结果是真实进程成本，所承载的功能范围有实质差异。4 KiB 返回还要验证慢客户端、共享所有者和输出限额，方能评价少复制方案。

嵌入式单独做了 8,192 键短/长面板。使用 F 的 65,536 键工具再独立复验，通用入口短读 Nazo/Kevy 吞吐 0.860×、线程 CPU/op 1.137×，单键入口 0.846×、1.108×，六轮 CPU 均不利。长读单键 CPU/op 0.961×，六轮有利。长 80/20 单键吞吐 1.098×、CPU 0.867×，六轮有利。改为单键入口未消除短读逆序。目标表预读降低 Nazo 自身的短读线程 CPU，比另一同形表预读分别为 0.827× 和 0.562×（8K/64K）；64K 预读仍只有 2/6 轮胜 Kevy。进程内历史有贡献，缓存层级、布局和线程状态各自贡献未识别。

## 历史约束

| 证据 | 本轮沿用 |
|---|---|
| [#42](https://github.com/nazozero/nazo-state/issues/42)、[F 应用边界实验](https://github.com/nazozero/nazo-state/tree/3620613e66353daa8aa1683c62841c17e5b59880/research/42-application-boundary)、[#62](https://github.com/nazozero/nazo-state/issues/62) | 保持默认安全哈希。区分读路径 +0.829 ns/op 的公开近差与另一执行上下文；历史私有控制不能泛化。 |
| [#51](https://github.com/nazozero/nazo-state/issues/51)、[#64](https://github.com/nazozero/nazo-state/issues/64)、[#73](https://github.com/nazozero/nazo-state/issues/73) | 排队可能放大 API 前首次延迟。闭环回复延迟与开放负载饱和、队列、服务时间分别解释。未来开放实验沿用排空后 CPU 栅栏。 |
| [#70](https://github.com/nazozero/nazo-state/issues/70)、[#71](https://github.com/nazozero/nazo-state/issues/71)、[#73](https://github.com/nazozero/nazo-state/issues/73) | 保留公开 API 下局部写/TTL 优势和 GETDEL 释放反例。专门双键快路径收益未稳定覆盖复合成本。保留独立错误路径修正的审查边界。 |
| [#49](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7308586255)、[#66](https://github.com/nazozero/nazo-state/issues/66)、[#74](https://github.com/nazozero/nazo-state/issues/74#issuecomment-7308257908) | 分域 Sync、回复前 Sync、同步后发布分别评价。维护时机改变空间、重放、写放大和停顿。保留组提交与严格恢复。 |

## 如何复验

Linux、Rust 1.100.0、Python 3.11+、GNU make/C 工具链。两次测量选同一环境的五个实际可用逻辑 CPU，四个固定客户端和一个服务 CPU。两个宿主均为 EPYC 9K65 KVM guest。将下方输出目录置于研究分支之外。

~~~sh
rustup toolchain install 1.100.0 --profile minimal
bash research/75-direct-replacement/reproduce.sh /tmp/nazo75-a 362,364,366,368 361
bash research/75-direct-replacement/reproduce.sh /tmp/nazo75-b 254,256,258,260 253 single
~~~

首站还跑合并开关。把两站 panel.jsonl 分别放入独立汇总目录，命名为 site1.jsonl、site2.jsonl，再放入首先生成的 flush.jsonl。保存各自同名 manifest。F 的 240 条配对如下生成，实验驱动自行取得计时锁。

~~~sh
mkdir -p /tmp/nazo75-summary
git fetch origin 3620613e66353daa8aa1683c62841c17e5b59880
git worktree add --detach /tmp/nazo75-f 3620613e66353daa8aa1683c62841c17e5b59880
cd /tmp/nazo75-f
bash research/42-application-boundary/build.sh /tmp/nazo75-f-build
python3 research/42-application-boundary/run.py /tmp/nazo75-f-build/target/release/app42 /tmp/nazo75-summary/f42-rep.csv --families dispatch,history --workers 254,256,258,260 --aux 253 --seed-base 0xc0421700
~~~

归档逐轮记录校验与表格再生成。

~~~sh
cd research/75-direct-replacement
sha256sum -c SHA256SUMS
python3 summarize75.py evidence
~~~

内存面板服务器 appendonly=no、save=''、noeviction、无 TLS，仅 loopback，四个闭环连接。所有 TCP 臂用同一 Rust RESP 客户端，代码从 #71 原样继承。嵌入式用同 ELF 的公开 API。Nazo 使用 RandomState；Kevy 官方默认非抗碰撞哈希，作官方产品控制，信任域差异保留。128K 操作或批次每轮，平衡四轮；吞吐无逐笔时钟，延迟独立逐批采样。CPU 计客户端进程及服务端 /proc tick，RSS/PSS 按进程实测汇总，含运行时与数据。开放容量上限、网络丢包或长期维护分位留空。常规预读结果与偶发低速短轮分别保留。

所有新核心操作通过公开 API。生产代码及 main 保持原样。

