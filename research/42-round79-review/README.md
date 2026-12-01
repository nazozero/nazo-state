# F · Round 79 四项修复复验

**前三项关闭；第四项在已列举的 Linux 接入错误范围内通过。** 采用固定时钟、单条 EXISTS 的一致可见时刻、单执行线程下的超限回复保护，以及已覆盖的接入失败隔离。跨内核的接入异常仍有一个明确的源码边界。结论适用于独立服务正确性，生产核心参照仍是 af3f425。

被审版本 `b422cbb9fb8f03910e5bf204d002aef8721d0fac`，直接父提交 `b795f19540ffd3b8f2b5b62af99793dac96f3e3c`，交付分支 `research/service-correctness-b795f195`。F 使用 Rust 1.100.0、Edition 2024、Cargo.lock，从逐文件匹配固定 Git blob 的输入独立构建 release 服务。未应用 round78 池化补丁。只增加本目录的审查、夹具和收据。[C 检查点](https://github.com/nazozero/nazo-state/issues/75#issuecomment-7314074940) · [上一轮 F 的四个问题](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7313426552)

## 判定与证据

| 修复 | F 的源码判断 | 新增验证 |
|---|---|---|
| 绝对期限、条件比较与重开 | 在可表示范围内，同一对墙钟 W₀ 和单调时钟 M₀ 建立精确对应。输入和持久化路径使用同一映射，实时计算、事务写入、改期限、checkpoint 和重放均保留目标 UTC。 | Memory、Sync 中，SET EXAT 后以等价 PEXPIREAT 的 GT/LT 重设均为 0。Sync 重开后，同一时刻 GT/LT、增加 1 ms 的 GT、再退回原整秒的 LT 依次为 0、0、1、1。另用实际 WAL 和 checkpoint 分别验证期限与相邻毫秒。 |
| 一条 EXISTS 的可见时刻 | 先按完整二进制键去重并保留出现次数。仅一个不同键时读一次；多个不同键进入一次原生事务，只取得涉及分片的锁，在取得最后一把锁后采一次 Instant。每个条目用同一时刻判断，再按次数累加。全 Keep 在编码、日志追加和同步前返回，Sync 仍执行健康检查。 | Memory、Sync 各 63 组，每组 63 个参数，不同键数逐一覆盖 1 到 63，混合命中、缺失、重复、空键和二进制键。126 组结果均与逐参数期望相等。Sync 的这组只读命令与随后两个条件不成立的请求前后，WAL 的 SHA-256 相同。 |
| GETDEL 预检及超限拒绝 | SET GET/GETSET、带期限修改的 GETEX 在同一更新回调中对超限回复返回 Keep。GETDEL 先借读检查、随后 take；当前唯一执行线程保证期间无同键替换，自然到期仍可使 take 返回 nil。 | 两种模式对 524,288 B 的值完整 GETDEL；第二次得到 nil。对自有临时原生目录中的 524,289 B 旧值，SET NX GET、GETDEL 拒绝，原生重开逐字节值及精确 UTC 正确，WAL 摘要相同。普通 SET 仍能合法替换，清除旧期限，重开后读回新值。 |
| accept/epoll 接入失败 | 列举的暂态 accept 错误在每轮 16 次预算内重试；资源失败使监听暂退，在约 50 ms 后尝试重注册。新 peer ADD 失败归还槽位，既有 peer MOD 的资源失败只结束该 peer。监听重注册继续遇到资源压力会再次退避。 | F 核对了 C 的 13 个 accept 与 2 个 peer ADD 单次注入收据以及断言，均检查既有连接、后续连接与槽位复用。MOD 与连续重注册失败是源码结论，未另作运行覆盖。 |

[独立 TCP 收据](tcp.json) · [时钟与重开收据](clock.txt) · [C 的 18 条记录](../75-service/round79/evidence/regression-a.jsonl)

### 时钟合同

在 Linux 可表示区间，映射为 M = M₀ + (W − W₀)，逆变换为 W = W₀ + (M − M₀)。绝对时间只在协议规定的单位转为 UTC；未来的墙钟时间点不会经由每次重新采样的两个时钟来比较。等值与相邻 1 ms 因而可以同时成立。原点的两个采样有先后，代数可逆不能保证物理 UTC 采样误差为零。旧日志可按其已编码期限重开，旧算法曾经引入的亚毫秒误差不能据此还原。[clock.rs](../../src/clock.rs#L22-L46) · [协议转换](../75-service/src/engine.rs#L140-L171) · [恢复](../../src/durable.rs#L92-L153) · [checkpoint](../../src/durable.rs#L296-L319)

F 用测试专用构造器指定两次开库的时钟原点，执行候选自身的持久化、清理与恢复，未调整主机时钟。向前跳时，原进程仍可见的键能在按新墙钟重开后立即过期。向后跳时，原进程已判为过期且 sweep 后驻留数为零的键，在 WAL 仍保有有效 Put 时可以重现，恢复出的 UTC 仍为原期限。这个结果有明确的历史条件：若后续 Delete 已退休该状态，或 checkpoint 已排除它，该旧 Put 不再支持恢复。服务进程内沿用固定对应关系，新进程启动时重新采样；同一进程若显式复用同一 FixedClock 开库，会继续使用原映射。通过的是这份合同，完整 Redis 墙钟跳变兼容性未获认证。默认构造器写入、fixed-clock 打开并 checkpoint、再由默认构造器打开的值和未来期限也通过了互操作检查。[定向夹具](clock_reopen.rs)

### 并发与执行成本

GETDEL 的两次调用之间若允许其他写者替换该键，预检结果就不再约束实际取出的对象。今后改变执行模型时，应保持同键从检查到变更的串行性，或在一次原子决定内完成检查和取走。只保证回复按序不足以维持该前提。条件 EXPIRE/PERSIST 同样保留上一轮的串行前提。全 Keep 事务无需持久 I/O，仍包含键复制、去重、独占有关分片等成本。[GETDEL](../75-service/src/engine.rs#L475-L493) · [EXISTS 分派](../75-service/src/engine.rs#L261-L296) · [核心锁、取时与 Keep](../../src/store.rs#L452-L492)

本提交确实更改了核心 manifest、lib.rs、durable.rs，并新增 clock.rs。fixed-clock 是可选特性，服务显式启用；默认内存 Store 的实现与本轮父提交相同。默认打开 durable 目录时仍使用旧的时钟策略。此前“核心源码逐字相同”的结论适用于上一轮，不能套用到 b422cbb9。本轮没有测量新代码的性能。[根 manifest](../../Cargo.toml) · [服务 manifest](../75-service/Cargo.toml)

### 接入错误的剩余范围

Linux accept(2) 手册还记载，部分内核可能返回 ETIMEDOUT。当前错误分类没有覆盖该值；若在 accept 返回，服务会从兜底分支退出。F 未在被审 loopback 部署观察到这一事件。将生产声明扩大到其他内核或网络策略前，可在接入错误分类处明确这种单连接失败应保留既有连接，并增加一项分类回归，继续保留真正 listener/epoll 故障的致命行为。50 ms 是重新尝试的时间，恢复耗时仍取决于资源是否恢复及 reactor 何时运行。[分类](../75-service/src/reactor.rs#L5-L29) · [重注册](../75-service/src/reactor.rs#L86-L97) · [接入分派](../75-service/src/reactor.rs#L191-L233) · [Linux accept(2)](https://man7.org/linux/man-pages/man2/accept.2.html)

## 收据与复验方法

C 的原 F 探针每种实现 96 个绝对时间比较，全部无误判。C 的核心测试收据为 default 42 通过，persistence 81 通过、5 忽略，fixed-clock 82 通过、5 忽略；服务定向单测 2 通过。C 的自然到期测试在不同键场景，Memory 的样本只观察到 63，Sync 只观察到 0；单时刻保证来自锁和取时位置，不能据样本断言捕获了命令内跨越期限的每种交错。F 没有重复 C 的旧矩阵、故障注入或性能测试。本轮采用决定只覆盖这四项修复。[C 的原探针](../75-service/round79/evidence/f-probe-a.json) · [C 的测试收据](../75-service/round79/evidence/receipt-a.json)

从独立检出根目录执行，work 指向新建的临时目录。第二个二进制仅用于准备和核对临时原生数据。时钟 example 编译借用候选源码正文，额外构造器仅提供合成原点。F 的正常服务使用默认服务特性，SHA-256 见 tcp.json。

```sh
q=research/42-round79-review
manifest=research/75-service/Cargo.toml
work=$(mktemp -d)
cargo +1.100.0 build --release --locked --manifest-path "$manifest" --target-dir "$work/target" --bin nazo-service-research
cargo +1.100.0 build --release --locked --manifest-path "$manifest" --target-dir "$work/target" --features study --bin native79
python3 "$q/check.py" --source . --service "$work/target/release/nazo-service-research" --fixture "$work/target/release/native79"
mkdir -p examples
cp "$q/clock_reopen.rs" examples/clock_reopen.rs
cargo +1.100.0 run --locked --features fixed-clock --example clock_reopen -- "$work/clock-dbs"
```
