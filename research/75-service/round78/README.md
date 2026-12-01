# #75 有界持久执行与完成回传：新增研究

父提交 `49d1cd59afd024985e770cdaa101c49a762d3615`，原生核心仍为 `af3f425c13d345e168eddb91dec60ee53baee237`。**已实现并实测四执行者候选；只保留研究补丁，不替换已接收的默认服务路径。** 单调用者 Pipeline64 的逐笔同步没有解决，扩大线程池不能解决同键依赖链。未合并 main，未修改原生引擎或持久化格式。

## 实际实现

[bounded-execution.patch](bounded-execution.patch) 是实际测量源码，作用于父提交的三个服务文件：main、RESP owned 参数及新增 durable_reactor。`evidence/receipt-{a,b}.json` 固定两站完整服务输入、原生 src、ELF、官方版本及环境；补丁重建后与两站输入逐文件一致。研究分支正常构建仍是已接收的 49d1 服务。

- 单 reactor 持有连接、解析、发送、输入输出边界与期限。四个固定执行线程，每线程容量 1 邮箱，完成队列容量 4，eventfd 唤醒。没有不受限的任务生产队列。所有线程仍绑在同一个 guest CPU，不通过增加服务核预算取胜。
- 每连接最多一个在途命令；正在执行的 slot 不复用，断连后的在途提交可能成功但没有 ACK。完成后按原连接次序继续；不是先乱序执行再排列回复。
- 使用完整字节键对在途命令做排他准入，包含读取及 EXISTS 的全部键。它保护现有条件 EXPIRE/PERSIST 的两次公开调用，避免并发服务写插入其间；没有新增另一份 TTL 真相。精确自然到期仍由原生核心决定。
- worker 调用原 `Engine::execute` 与公开 DurableStore；只在同步、发布及 API 返回后回传各自结果。错误清空未确认回复、返回 MISCONF 并终止该连接；panic 使进程失败关闭。没有提前 ACK、推测发布、取消已提交调用或把多条命令改写成一种新事务。
- 维护 sweep 也使用一个执行槽，过期 tick 合并，并优先获得下一个空槽。不会为读尾延迟隐藏清理工作。没有引入 checkpoint/shrink 接口。
- 回复缓冲跟随任务往返复用。`study` 专用开关允许在**同一 ELF**切换 inline / 1 worker / 4 workers，以及回复 fresh / reuse。生产特性构建没有这些开关；内存服务不经过新线程池。

这仍是独立候选，不是全 RESP/多键事务兼容或安全上网服务。候选的存储命令分类必须随公开命令集一同维护，未来增加新存储命令不能留在 reactor。

## 新证据与决定

完整中位数、范围、配对胜负和逐轮记录在 [TABLES](TABLES.md) 与 [evidence](evidence/)。下表为同一最终 ELF、B 站三轮**逐轮比值的中位数**；每轮固定 1024 命令、Pipeline64，不逐笔计时。

| 工作量 | pool / inline 吞吐 | 服务 CPU/op | 吞吐改善轮数 |
|---|---:|---:|---:|
| 4 连接独立 INCR | 1.944× | 0.700× | 3/3 |
| 16 连接独立 INCR | 2.284× | 0.684× | 3/3 |
| 4 连接 64 B SET | 2.008× | 0.707× | 3/3 |
| 4 连接 4 KiB SET | 2.100× | 0.773× | 3/3 |
| 单连接 INCR | 1.044×，范围 0.984–1.080 | 1.098× | 2/3 |
| 4 连接同键 INCR | 1.092×，范围 0.932–1.179 | 1.091× | 2/3 |

**自然合批是真实收益，但覆盖有限。** 独立插桩进程执行真实 fdatasync：4 连接独立 INCR 为 477/476/477 次同步，16 连接为 457/441/447；inline 与 1 worker 均为 1024。单连接和四连接同键始终 1024。核心 [Committer](../../../src/commit.rs) 在一个调用者同步期间接受其他调用者的 pending tickets；[DurableStore](../../../src/durable.rs) 的同步调用等待确认后才发布、释放相关状态。单连接必须等待前一调用完成才能执行下一命令，同键命令也必须串行；增加服务执行者并没有创建可准备依赖后继的边界。不能把同步次数下降直接等同于所有资源都下降：4 连接 INCR 的总 CPU/op 有一轮反而升高，表格保留了它。

**释放 reactor 有效果，存储隔离不完整。** 真实同步前设置保持门，待释放后仍执行真实系统调用。先投递无依赖读取时，pool 有 30 个以上的冷读在释放前完成，inline/one 为零；任何写 ACK 和同键 GET 均未提前完成。反过来先投递四个持久写，六次都只有 PING 返回，32 个独立 GET 全部等待。网络线程自由不意味着存储 API 有可用执行资源；准确键互斥也不意味着不同键落在不同核心分片。实验没有观测历史运行的哈希路由，不将缓存、调度或某个分片冲突当作已证实原因。

**开放负载的尾延迟改善有明确 CPU 代价。** B 站固定 GET 5000/s，加另一连接 Pipeline64 Sync SET，每轮 20 s：inline 与 pool 都完成 100000 个 GET、零丢弃。TCP P99.9 中位 8.926→0.719 ms，计划到达至回复 P99.9 为 9.141→2.397 ms。总 CPU 为 13.43→31.34 µs/已完成操作；服务平均核数 0.0289→0.0969。总 CPU 分母包含 GET 与实际完成的 writer 命令，不能称为纯读取 CPU。单执行者移交丢弃 82.37%–83.00% 的探针，明确不采用。代码中的单命令移交、参数拥有化、队列及唤醒增加了工作，但本轮没有把各项成本分别定量归因。

**保留失败轮次。** A 站早期 v1 pool 一轮只完成 28832/100000，丢弃 71168；另两轮零丢弃。该原型仍使用逐任务新回复缓冲，且尚未修正 oversized-frame/EOF 的区分。附带 [v1 源码 delta](prototype-v1-from-final.patch) 和完整三轮；最终版本未在 A 重跑完整开放配对，因此不能宣称回复复用解决了该积压。最终 A 的 120 s 检查完成 600000 GET、零丢弃，TCP/E2E P99.9 为 1.805/3.434 ms，仅证明这个运行点。

**内存收益不稳定。** 相同 ELF、相同连接轮换后做 512 连接慢客户端压力，reuse 相对 fresh 的峰值 PSS 三轮降低，关闭后 PSS 没有稳定下降。显式 malloc_trim 后三种路径均降到约 2–4 MiB，证明分配器保留的空闲页对残留 PSS 有实质贡献；不是断言每一页的来源。trim＋一次真实 Sync＋TCP 为 2.86–7.72 ms，不能全部算作 trim。没有把自动 trim 加入候选。内核排队载荷另计约 242 MiB；用户态逻辑边界不等于 KV/WAL、分配器及 socket 总内存硬上限。

**仍远未追平官方同步 ACK 部署。** 新增同连接、同 Pipeline64、同命令数及单服务核对照：四连接 INCR 完成率中位 Nazo 1745、Redis 99421、Valkey 73452 op/s；四连接 4 KiB SET 为 1596/9144/7812。这是很短的固定工作量完成率，包含客户端校验及资源采样，不能称最大持续吞吐。Redis/Valkey 使用 AOF always，其内存发布时序不同于 Nazo Sync-before-publish；不以此伪造相同内部保证的排名，也不删除 Nazo 的保证来追平。官方单连接 Pipeline64 的 16 次同步继承 round77，不为本轮重复计数。

## 独立正确性及界限

最终源码 release/study 构建及 `cargo +1.100.0 check --locked --offline --all-features --all-targets` 通过；未改动 core 文件。最终候选新检查包括：

- 全闭环整数返回值排列、各连接递增、SET 完整终态；64 条半关闭 pipeline 次序；24 波并发条件 PEXPIRE NX 恰好一个赢家；1024 个重复键 EXISTS 只返回 0 或 63。
- 真实 redis-py 6.4.0、池重连、最大键值、错误 pipeline、不支持事务/WATCH 的安全拒绝。2048 次连接轮换及 4096 回复、RST、QUIT、半帧；oversized bulk 后的哨兵写未执行。
- 512 连接包含 128 半帧、128 停读、255 空闲及控制连接；背压后的 128 个写、超额连接写及半帧写未执行。没有重复旧 1484 项差分完整矩阵。
- 256 个 Sync 有序回复，SIGKILL 重开确认计数及 TTL；真实同步成功后 EIO，只回 MISCONF，后续同连接写不存在；已确认数据保留，未 ACK 的完整记录允许恢复。保持门另覆盖并发失败及 ACK 重开检查。不是物理掉电证明。

**封存时收到的新独立审查：完整正确性尚未通过。** F 的 [6c467239 报告](https://github.com/nazozero/nazo-state/blob/6c46723996786af5f8485f9d921a4941dcff2e3f/research/42-service-review/README.md) 实测了绝对期限相等时 GT 误判，以及重复键 EXISTS 跨自然到期返回不一致计数；另以源码指出原生旧目录超限值可能在报错时仍发生变更、新连接 accept/epoll 注册错误可能终止整个服务。本轮 engine.rs 未改动，所以未修复这些继承问题。字节键准入只排除并发服务写，**没有冻结自然时间，不能称多参数 EXISTS 获得完整命令原子性**。1024 次返回 0/63 的检查只覆盖并发 SET/DEL，没有 TTL 跨界。本轮普通整数/SET 的性能证据不依赖这些缺陷，但整个服务仍不具备晋级资格；四项修复应先于下一轮架构晋级。本轮不通过扩大事务或时间语义掩盖它们。

U 的 [同请求时序补证](https://github.com/nazozero/nazo-state/issues/75#issuecomment-7313173275) 区分了 epoll 就绪前、就绪后及 recv 后等待，确认 250 µs 不是响应上界；本轮保持门与饱和实验与此一致，不重复其打标跟踪。S 的 [583b0d22 恢复结案](https://github.com/nazozero/nazo-state/issues/75#issuecomment-7313253626) 要求完整公开 open 成功后才认为服务就绪；本候选沿用原 open，没有首读延迟恢复。

测量限制：两站均 EPYC 9K65/KVM、8 CPU cgroup 配额、overlay，非物理核独占；不进行已结案设备资格研究。三轮进程各自使用默认安全随机哈希，键字节和工作量相同，未固定或观察核心路由。批次面板没有逐笔尾延迟；开放面板的 TCP 延迟仍包含协议、API 前排队、引擎和调度，未观测项不拆出虚假数字。开放负载最大待回包 128，拒绝和未达到十万样本的 P99.9 均显式报告。新面板只采服务 RSS/PSS，不能冒充客户端＋服务端总内存；CPU 已计所有服务线程及客户端。两分钟持续性不外推到小时/天、完整 WAL 回收或生产 SLA。

## 最小下一步及研究边界

**保留 49d1 作为待修复基线；不晋级这个通用线程池，不采用单 worker 移交。** 默认源码不变不是对 F 新缺口的放行。四 worker 候选作为可重建的收益与反例证据交 F/U，而不是偷偷变成默认实现。

下一项需要审查的真实接口边界，是**有界、有序的 prepare / commit-batch / publish / complete**：允许后继在私有待提交状态中计算，保留原事务编码、逐命令结果与票据；一次真实同步确认多个已准备的命令，之后按依赖发布、各自 ACK。它不能把命令融合成不同的原子性合同，不能让同键读看见未持久状态，失败必须覆盖整批未确认结果。这是待验证的最小研究问题，**不是本轮已经实现或已证明正确的优化**。先对单连接 Pipeline64 和上述饱和反例做最小完整试验，再考虑更广架构。

S `a44e9bf7e0cc8ba3868e9f1e16c1641f5fa53c5a` 的已发 ticket 持锁、重复反序列化反例；P `6c154ff275eb61f4565e7fc0dcac5618cbddcfaa` 的物理分片附带等待；T `acb895ce081212c2472530c398c61a5205a628b4` 的 TTL 精确性及维护成本均已吸收。没有合并其候选，未重复 checkpoint、锁、TTL 内部专项。本轮服务层准入解决的是并发入口语义，不宣称解决上述 core 边界。

## 最小复现

Linux；Rust 1.100.0、Edition 2024；release、thin LTO、1 codegen unit、默认 target、无 RUSTFLAGS。官方 Redis 8.12.0 `215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2` 与 Valkey 9.2.1 `d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef` 构建继承 round77；实际二进制摘要已重新读取。不要把 Windows autocrlf 转换后的文件直接作为 Linux 字节摘要。

```sh
# 在新的独立 checkout 中，从本研究提交开始（默认服务源仍是 49d1）。
d=$PWD/research/75-service
q=$d/round78
git apply --check "$q/bounded-execution.patch"
git apply "$q/bounded-execution.patch"
cargo +1.100.0 check --locked --all-features --all-targets --manifest-path "$d/Cargo.toml"
cargo +1.100.0 build --locked --release --manifest-path "$d/Cargo.toml" --bin nazo-service-research
cp "$d/target/release/nazo-service-research" /tmp/nazo78-service
cargo +1.100.0 build --locked --release --manifest-path "$d/Cargo.toml" --features study --bin nazo-service-research
cp "$d/target/release/nazo-service-research" /tmp/nazo78-study
cc -O2 -shared -fPIC "$q/gate.c" -o /tmp/nazo78-gate.so -pthread
cc -O2 -shared -fPIC "$d/round77/sync_probe.c" -o /tmp/nazo78-sync.so
cc -O2 -shared -fPIC "$d/round77/sync_error.c" -o /tmp/nazo78-error.so
# Python redis==6.4.0；固定 wheel 与依赖安装见父目录 requirements.txt。
# B 站 server=253, client=254, writer=256；A 对应 361,362,364。
# server 的所有 worker 继承同一 CPU affinity。不要自行增加服务核预算。
a="--candidate /tmp/nazo78-study --core 253 --client 254 --writer 256"
python "$q/study78.py" $a --panel batch --phase count --preload /tmp/nazo78-sync.so --cases 1:64:0:0,4:64:0:0,4:64:1:0,16:64:0:0 --output /tmp/count.jsonl
python "$q/study78.py" $a --panel batch --phase performance --output /tmp/performance.jsonl
# R、V 指向固定官方 redis-server、valkey-server。
python "$q/study78.py" $a --candidate /tmp/nazo78-service --panel batch --arms pool,redis,valkey --redis "$R" --valkey "$V" --cases 1:64:0:0,4:64:0:0,4:64:0:4096 --output /tmp/deployment.jsonl
python "$q/study78.py" $a --panel open --output /tmp/open.jsonl
python "$q/study78.py" --candidate /tmp/nazo78-service --core 361 --client 362 --writer 364 --panel open --arms pool --rounds 1 --seconds 120 --output /tmp/long.jsonl
g="--candidate /tmp/nazo78-study --preload /tmp/nazo78-gate.so --core 361 --client 362"
python "$q/check.py" $g --panel gate --output /tmp/gate.jsonl
python "$q/check.py" $g --panel gate --arms pool --saturate --output /tmp/saturation.jsonl
python "$q/check.py" --candidate /tmp/nazo78-service --preload /tmp/nazo78-gate.so --core 361 --client 362 --panel semantic --output /tmp/semantic.jsonl
python "$q/resources.py" --candidate /tmp/nazo78-study --preload /tmp/nazo78-gate.so --core 361 --output /tmp/resource.jsonl
for panel in durable fault; do
  python "$d/round77/check.py" --candidate /tmp/nazo78-service --preload /tmp/nazo78-error.so --core 253 --panel "$panel" --output "/tmp/$panel.jsonl"
done
python "$q/summarize.py"
(cd "$q" && sha256sum -c SHA256SUMS)
```

所有计时脚本内部串行持有 `/tmp/nazo-state-round5-timing.lock`，不要再在外层加同一把锁；输出必须不存在，避免覆盖证据。计数/保持门/故障/trim 与正常性能进程严格分开。v1 复建仅在已应用最终补丁后再应用 `prototype-v1-from-final.patch`，其原型 ELF 摘要为 `fbd59094fe136511ef9028ded0cfe785204eb4d71ce783d0a758cba692226424`，不是最终 ELF。归档只有小型源码补丁、逐轮摘要及校验清单，没有二进制或大型日志。
