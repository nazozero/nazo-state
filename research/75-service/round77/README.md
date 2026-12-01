# #75 服务基础架构收敛：新增研究

父检查点 `48e666153c42611b50ded1d9c625835c86e2167a`，原生核心仍为 `af3f425c13d345e168eddb91dec60ee53baee237`。这轮没有重跑原 246 进程面板或 1484 项差分。新增源码在 `../src/reactor.rs`、`../src/main.rs`、`../src/engine.rs`；所有最终构建及同 ELF 消融对应这份源码，身份见 `evidence/receipt-{a,b}.json`。

## 决定及因果证据

采用三个服务层改动，原生核心、事务编码、提交、恢复均未修改：

1. **单 reactor 保留，改为 level-triggered epoll。** 每轮只处理就绪连接与已解析缓冲中的待办工作；空闲连接的期限检查放在既有 50 ms 维护 tick。旧 poll 调度器只在 `study` 构建内保留作同 ELF 对照。B 站原 48e6661 在 4 活动＋500 空闲下，60k/s 的截止完成率只有 87.90%–94.81%。A 站同 ELF 切换调度器，同负载服务 CPU 中位 1.000→0.270 核，P99.9 中位 32.588→0.592 ms，三轮两项均改善。消除的是每轮构建/扫描所有活动 fd 的组合成本；没有单独归因到内核 poll 或用户态扫描。4 活动无空闲、64 活动＋384 空闲的 P99.9 中位存在退化反例，不能称为所有尾延迟都改善。
2. **Sync 实例在完整命令之间按 250 µs 时间预算让出连接。** 内存实例不读取逐命令时钟；仍保留 64 命令和 32 KiB 回复上限。真实同步下，同一最终研究 ELF，仅切换预算：独立 GET 的 TCP P99 中位 234.365→12.773 ms；旧策略每轮拒绝 4160–4367/10000，新策略三轮零拒绝。同步调用自身 P50 接近，1.407/1.422 ms。额外在真实 fdatasync 前等 5 ms 的反事实仍复现，但新策略一轮也有 22 次拒绝。预算只在命令完成后检查，**不是调用抢占、250 µs 响应保证或存储隔离**。
3. **不支持的 MULTI/WATCH 报错并关闭。** 原版真实 redis-py 默认事务 pipeline 会收到错误，但其中 SET 已落入数据库；官方两者因队列命令错误中止事务。候选在事务入口拒绝，不执行其后子命令。它仍不支持事务，不能把“安全拒绝”描述为 Redis 事务兼容。

短探针 2000 请求/s，每轮 5 s，独立进程持续写另一个键，探针最大 128 个待回包请求；记录生成迟到、TCP、计划到达至回复及拒绝。每轮不到十万样本，P99.9 不报告。同步实验的延迟注入和记录器都先/后执行真实 fdatasync，绝不假装同步成功。正式部署比较不加载这些记录器。

## 已确定的剩余成本

**强同步批量吞吐仍很弱，且原因有直接计数。** 相同 1024 个已 ACK 的 INCR，单请求时三者均调用 1024 次 fdatasync；Pipeline64 时，Nazo 仍为 1024 次，Redis/Valkey 各 16 次。原生 `Committer` 需要并发提交才能自然合批，单执行调用者在上一笔提交返回前无法交付下一笔。Redis/Valkey 则在事件循环 AOF flush 前积累命令。最终无插桩同步对照中，写吞吐中位约 576 / 33695 / 28795 次/s，独立读 P99 为 29.657 / 19.309 / 48.934 ms。

这组对照是同步 ACK 的部署事实。Redis/Valkey 的内部内存发布顺序不同于 Nazo 的同步后发布，不能据此声称在相同内部保证下落后 58 倍，也不能去掉 Nazo 的同步来追平。相关源码：[Nazo Committer](../../../src/commit.rs)、[Journal](../../../src/journal.rs)、[Redis beforeSleep](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/server.c#L2098)、[Redis AOF](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/aof.c#L1626)。

**慢命令及维护仍能阻塞无依赖连接。** 最终研究 ELF 的定向跟踪：63 个 16 KiB 键的 EXISTS 出现 22 次 ≥200 µs 执行段（最大 248 µs）；65536 个 256 B 值集中到期后，8 次 sweep 达 1.7–2.7 ms，并与独立读等待区间重叠。无到期对照没有 ≥200 µs 的 sweep。512 KiB GET 压力的独立读最大值约 5.58 ms，但执行段没有 ≥200 µs 记录，不能把该尾部直接归因于复制、缓存或调度。记录阈值也不证明更短执行成本为零。当前网络 API 只暴露自动 sweep，没有 checkpoint/shrink 命令；本轮不假造这种生产路径。

**最小后续路径：** 内存服务先交 F/U 独立验收这三个改动。若强 Sync 服务需要跨连接隔离和批量吞吐，下一项研究应是服务层的有界持久执行/完成回传，先保持连接顺序及同步后发布；不能简单并发调用全部命令，因为条件 EXPIRE/PERSIST 的两次公开 API 调用目前依赖单执行线程。TTL 内部扫描交给 T，checkpoint 内部成本交给 S，避免重复。此轮不引入工作线程池，不改核心，不合并 main。

## 验收与限制

- 最终构建：真实 redis-py 6.4.0 的默认事务拒绝、连接池重连、非事务流水线顺序、最大 512 KiB 键＋512 KiB 值；2048 个连接轮换、4096 个有序回复，覆盖大回复中 RST、QUIT 后夹带写、半帧断开。重复 32 波期间 PSS 在热身后保持约 3497 KiB，收尾 2969 KiB。它不是完整 RESP3、事务、多键写、AUTH/TLS、集群兼容验收。
- 512 连接同时存在：128 半帧、128 停读、255 空闲、1 控制。尝试排队 2 GiB 输出时，服务 PSS 约 138.3 MiB，期限回收后约 7.8 MiB，所有关闭后约 7.3 MiB；128 个背压后的写、超额连接写和半帧写均未执行。**另有 241.5 MiB 内核 TCP 排队载荷**，不是 RSS，亦不是 skb 实际内存费用上界。输入输出有逻辑边界，KV 数据集仍没有 maxmemory/驱逐，不能声称进程总内存硬封顶。
- 256 个同步有序回复、SIGKILL 后状态与 TTL 恢复通过。真实 fdatasync 成功后注入 EIO：只返回 MISCONF，停止后续同连接写，其他存储读进入失败状态；重开保留已确认键，同时可恢复未 ACK 的完整记录。没有将未确认等同于必定不存在。没有进行物理掉电实验。
- 正式部署面板固定官方 Redis 8.12.0 `215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2`、Valkey 9.2.1 `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef`，继承上一检查点构建；单服务 CPU、默认安全哈希、相同连接预算 512，内存模式不启用持久化；Sync 对照为 AOF always。Rust 1.100.0、Edition 2024、release/thin LTO/1 codegen unit。两站均 EPYC 9K65 KVM、8 CPU 配额、overlay；没有物理核独占。源码和 ELF 摘要、CPU 绑核、环境、每轮样本均在 evidence。
- B 站最终面板 4/64/256 活动、0/384/500 空闲，固定 60k/s 的 80/20 混合。每格三轮，总 CPU/op 相对两竞品全部 3/3 较低；P99.9 并不全胜，低连接对 Valkey 为 1.205×且三轮均较高。RSS/PSS 同时记录客户端和服务端；256 个负载线程的内存主要来自客户端，不能归给引擎。[完整七项指标、范围及逐轮胜负](TABLES.md)。这不是最大可持续吞吐搜索。
- 最终构建的 600 s、64 活动＋384 空闲、40k/s 混合另列为持续性验收，结束时校验 8192 键；不把不同持续时长或不同站点排成性能名次，不延伸成小时/天级和持久日志维护证明。

只归档最终源码对应的测量、旧生产基线的发现数据，以及必要反例。中间 poll 候选的性能、被终止的中间长期试跑、依赖安装前的失败检查不进入成绩；初期三个 180 s 试跑也不作性能排名，其中一次 Redis 试跑遇到旁路编译。完整可用结论见 CHECKPOINT，逐轮数据不包含大型原始日志。

## 最小复现

从本提交根目录执行；上一检查点的官方构建方法仍适用。依赖安装见父目录 requirements.txt（固定 wheel SHA-256）。所有测量串行持有 `/tmp/nazo-state-round5-timing.lock`；不要在外面再加同一把锁。

```sh
d=$PWD/research/75-service
q=$d/round77
cargo +1.100.0 build --locked --release --manifest-path "$d/Cargo.toml" --features bench
cp "$d/target/release/nazo-service-research" /tmp/nazo77-final
cargo +1.100.0 build --locked --release --manifest-path "$d/Cargo.toml" --features study --bin nazo-service-research
cp "$d/target/release/nazo-service-research" /tmp/nazo77-study
cc -O2 -shared -fPIC "$q/sync_probe.c" -o /tmp/nazo77-sync.so
cc -O2 -shared -fPIC "$q/sync_error.c" -o /tmp/nazo77-error.so
# R / V 指向上述固定官方版本的 redis-server / valkey-server。
# 这里用 B 站 CPU；A 站对应 server=361, probe=362, aggressor=364,
# producer=363, workers=362,364,366,368。先匹配自己的可用 CPU。
args="--candidate /tmp/nazo77-final --redis $R --valkey $V --load $d/target/release/service-load --server-core 253 --probe 254 --aggressor 256 --producer 255 --workers 254,256,258,260"
python "$q/study.py" $args --panel scale --arms candidate,redis,valkey --rounds 3 --seconds 3 --rate 60000 --output /tmp/scale-final.jsonl
python "$q/study.py" $args --poller /tmp/nazo77-study --epoller /tmp/nazo77-study --panel scale --arms poller,epoller --rounds 3 --seconds 3 --rate 60000 --output /tmp/epoll-paired.jsonl
python "$q/study.py" $args --uncapped /tmp/nazo77-study --sliced /tmp/nazo77-study --preload /tmp/nazo77-sync.so --panel isolation --cases sync64 --arms uncapped,sliced --rounds 3 --seconds 5 --output /tmp/sync-same-elf.jsonl
# 同一命令加 --delay-us 5000，另一个输出文件，得到延迟反事实。
python "$q/study.py" $args --panel isolation --cases sync64 --arms candidate,redis,valkey --rounds 3 --seconds 5 --output /tmp/sync-epoll.jsonl
python "$q/study.py" $args --sliced /tmp/nazo77-study --panel isolation --cases idle,large,hash,expiry_none,expiry --arms sliced --rounds 1 --seconds 4 --trace --output /tmp/trace.jsonl
python "$q/sync_count.py" --nazo /tmp/nazo77-final --redis "$R" --valkey "$V" --preload /tmp/nazo77-sync.so --core 253 --output /tmp/sync-count.jsonl
for panel in compat boundary durable fault churn watch; do
  python "$q/check.py" --candidate /tmp/nazo77-final --core 253 --panel "$panel" --preload /tmp/nazo77-error.so --output "/tmp/check-$panel.jsonl"
done
# compat 可额外提供 --baseline 指向 48e6661 编译的服务、--redis "$R" --valkey "$V"。
python "$q/study.py" $args --panel long --arms candidate --rounds 1 --seconds 600 --rate 40000 --output /tmp/long-final.jsonl
python "$q/summarize.py"
cd "$q" && sha256sum -c SHA256SUMS
```

脚本的 `--output` 要求目标文件不存在，防止覆盖前一轮证据。最终汇总用已归档文件；复跑时应将新结果放入独立目录比较，不覆盖证据。
