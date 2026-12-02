# 持久化机制最终工程审查

## 采用决定

| 方案 | 决定 |
| --- | --- |
| 生产单路 WAL | 强对照。实测来自 GitHub main `5498d2ee9c779de99644a19342225681ce82d7e4` 的归档，核心源码原样构建。 |
| 单路命令 AOF v1 | 淘汰。真实公开 API 构造的过期值占用了下一有效值需要的独占资源。开库返回 InvalidData。 |
| 单路索引式命令 AOF v2 | 固定为独立候选，适用范围为显式选择新格式的原生存储。源码可单独启用 `command-aof`，无需编译或启用四路。已有生产库可继续使用原格式，迁移尚未验收。 |
| 四路 WAL V3 | 暂缓。已验证的历史依赖和回收边界保留。首错后已获 I/O 所有权的独立写仍能在错误返回之后落盘并在重开后出现。 |
| 四路命令 AOF v1 | 暂缓。具有相同的跨路首错边界，仍走 v1 的原生对象构造流程。 |
| COW 直接与自然合批 | 接收的实验工作区冻结。性能、实占空间、部分混合读尾延迟和静默回退反例留在此前证据中。 |

## 源码、记录格式和提交边界

审查工作区基于 `a0ead81b6e58f243c315f75be253226454466e3d`，
继承单路最新 v1 和四路 V3 工作区。三个 Linux 容器使用 Rust 1.100.0、
Edition 2024。依赖树、构建 ELF 与源文件 SHA-256 在 results 中。单路
索引式 AOF 使用已有 Serde、Postcard、CRC32 和同步设施。四路特有的
依赖是 `getrandom 0.4.3`，为每次打开生成写历史身份。

| 实现 | 文件与载荷 |
| --- | --- |
| 单路 WAL | `NZSTATE1`。单事务 Postcard 向量，Put 含完整后像和绝对期限，Delete 只含键。 |
| 单路命令 AOF v1 | `NZAOF001`。为续期或取消过期增加 `SetDeadline`，恢复阶段暂存每个仍在历史中的原生值。 |
| 单路命令 AOF v2 | `NZAOF002`。帧内逐操作解析。Put 含键、期限、8 字节小端值长度，随后直接编码完整后像。SetDeadline 只含键和绝对期限。Delete 只含键。 |
| 四路 WAL V3 / 四路命令 AOF v1 | 控制帧魔数分别为 NUL 加 `NZPRT03` 与 NUL 加 `NZPCMD1`。每事务固定增加 120 字节，含本记录及四路前驱的序号和 128 位打开身份。 |

外层共有帧头 20 字节，由长度、长度补码、CRC32 组成。索引式 AOF
先验证全部完整帧和操作边界，记录最终偏移，按最后一笔 Put 的物理地址顺序
只读取并反序列化有效值。所有完整帧仍经过 CRC 和操作边界校验，V 的类型校验及
构造发生在最终有效值上。底层独占锁覆盖索引、取值和截尾。应用层错误发生时，
截尾尚未执行。原 WAL 与两个命令 AOF 版本通过格式头
区分，没有原地升级路径。现有服务的固定时钟构造尚未接入新格式。持久键值要求调用方维持同一序列化模式。新格式索引阶段
按键的 Rust Hash/Eq 比较，普通公开读仍使用安全默认哈希和原生借用。

TTL 缩短到过去与 Delete 同形。续期和取消过期使用绝对期限，无需构造新值。
整数目前走提交后像，Postcard 已把 i64 编成变长数值。四笔覆盖在 WAL 与 AOF v2
分别占 172 和 200 个帧字节，溢出的 Keep 没有新增记录。是否引入整数增量取决于
可核实的基础版本、溢出语义和典型整数范围。任意用户回调可以产生任意新值，无法
从回调名称恢复。字段补丁需要一个限定的确定性命令及能够绑定的原版本。

四路事务完整留在一个 lane。单路和每条 lane 均保持持有相关数据锁、等待同步、
原子发布、逐调用 ACK。四路检查前驱身份、局部序号、全局唯一性和代际校验。
用户解码出错时，已推迟在其他 lane 上的截尾修复。

## 可复验的故障与限制

- 独占值反例由互斥占用资源的非 Clone Serde 类型触发。生产 WAL 在含重复 TTL
  后像时也有已知泛型限制。AOF v2 通过续期后的单次构造、过期键释放后由不同键
  复用同一资源、非 Clone 值、最后有效值顺序等定向复验。
- V3 使用真实进程同步确认后 SIGKILL，并交换两条真实分叉的 lane 文件。损坏了
  仍有后继可作证的前驱时拒绝，保留原文件。全库一致旧镜像仍可开。没有幸存见证
  时旧镜像与合法短历史不可区分。
- 四路 WAL 与四路命令 AOF 各做了 5 个真实 SIGKILL checkpoint 切点，覆盖控制文件
  rename 前，以及逐 lane 清理前。每次验证两个已 ACK 值，继续写新值和再做一次
  checkpoint 后重开验证。普通用户解码失败与跨 lane 截尾保全有单元回归。
- 首次 A 的真实 write 在写一字节之前注入 EIO。B 已获 I/O 所有权，但在首笔
  write 前暂停。A 的公开 API 返回错误后，才让 B 写入。两个四路版本中 A、B 都
  没有 ACK，B 仍能同步并在 SIGKILL 后重开出现，后续新调用 C 未获准入。两个
  单路版本中 B 没有落盘。一般 API 允许失败事务恢复为全有或全无，这个实测差异
  界定的是更严格的首错后缀抑制边界。
- 以上分别采用真实进程终止、Linux 系统调用错误注入、文件交换和人工帧损坏。
  各自证据范围不同。文件系统实际块分配由文件系统决定，逻辑字节与物理块分别计量。

## 超物理内存

v2 已把恢复时的键定位和 V 反序列化分开，能从通过校验的索引按偏移取最终值。
目前开库仍会构造全部有效 V，索引也要扫描所有历史。在线按需访问还需让索引管理
文件世代、范围、校验、有效期限和提交版本。在同步后发布新索引，旧映像由读者
持有到释放，压缩回收期间保留可访问的旧位置。数据放到盘上后，较多键场景的索引
本身也要分页。当前单帧 checkpoint 的内存成本需要重新设计。可重复构造的不可变值
与拥有外部资源的原生对象应使用明确不同的驻留合同。

## 定向性能与既有不利项

54 个正式定向进程的 [绝对指标中位数](results/pair-summary.md)、[逐轮数据](results/pairs.csv)
和 [环境及 ELF](results/paired-env.txt) 可复核。4 KiB 续期时 v2 降低了日志字节、
CPU/op 和重开耗时，但这一组三轮的吞吐中位数从 1,290 降至 987 ops/s。
同一 h86 容器用同一 ELF、同一随机种子、每进程 2,048 次操作做了四轮配对。WAL 和
v2 的吞吐中位数分别是 1,359 和 1,696 ops/s，CPU/op 是 34.95 和 25.46 µs，
四轮 v2 均领先。独立的同步计数小样本是 248 对 238，均最多一个在途同步。
两组排序不同，现有证据不能把差异归因到特定系统或实现成本。覆盖负载没有稳定
收益。[同 ELF 逐轮数据](results/same-elf-ttl.csv) · [同步计数](results/ttl-sync.txt)

此前 [682 个有效进程与 COW 反例](inherited-682/results/summary.md) 原样归档。4 KiB 混合在 h86 上四路 AOF 为 7,272 ops/s，
Kevy 为 8,141。在 jnp 上分别为 10,707 和 10,277，而读 P99 分别为 545.66 和
231.29 µs。h86 的 64 B 覆盖中，四路 WAL V3 为 1,551 ops/s，Kevy 为 1,972。
4 KiB 续期历史由 2,048 增至 8,192 次操作，四路 AOF 与 Kevy 的吞吐排序反转。
COW 的读尾部、空间与损坏回退反例全部沿用既有证据。复验未扩大这些场景。

全 workspace release 测试通过 151 项。另执行首错与 checkpoint 专项和新格式的单
feature 回归。[测试输出](results/tests.txt) · [首错日志](results/first-error.log) ·
[Checkpoint 切点](results/checkpoint.log) · [分叉历史回放](results/fork.json)

## 复现

```sh
cargo +1.100.0 test --locked --release --workspace --all-features
cargo +1.100.0 test --locked --release --features command-aof --test indexed_aof -- --nocapture
cc -O2 -fPIC -shared -Wall -Wextra research/durability-final-audit/first_failure.c -ldl -o /tmp/nazo-first-failure.so
NAZO_FIRST_FAILURE_LIBRARY=/tmp/nazo-first-failure.so cargo +1.100.0 test --locked --release --all-features --test parallel_failure_audit -- --ignored --exact first_error_distinguishes_serial_queue_from_an_inflight_lane --nocapture
NAZO_FIRST_FAILURE_LIBRARY=/tmp/nazo-first-failure.so cargo +1.100.0 test --locked --release --all-features --test parallel_failure_audit -- --ignored --exact checkpoint_crashes_preserve_confirmed_state_and_allow_another_checkpoint --nocapture
cargo +1.100.0 build --locked --release --manifest-path research/parallel-batched/Cargo.toml --features parallel --bin witness-loss
python3 research/durability-final-audit/fork_witness.py research/parallel-batched/target/release/witness-loss /path/to/scratch
```

性能对照使用同一台 Linux overlay 容器的四调用者、256 随机键、固定 1024
操作和三轮平衡配对。TTL 4 KiB、64 B 覆盖、4 KiB 覆盖各有单独计时和非逐笔
计时两组。回读核验每次重开后的完整值。这个样本规模不报告 P99.9。
前一轮 682 个有效测试进程及全部不利项见 [冻结的历史资料](inherited-682/README.md)。
准备三个源码目录 `production/`、`v1/`、`final/`，分别使用本报告的 main 归档、
上一轮 `research/c-command-aof` 工作区和本工作区。运行
`bash research/durability-final-audit/build_pairs.sh /path/to/scratch`，源码身份见
[SHA-256 清单](results/final-source.sha256)。要复跑同 ELF 的续期对照，在相同目录
运行 `python3 research/durability-final-audit/pair.py /path/to/scratch --same-elf-ttl`。

## 制品身份

[归档资产校验表](results/archives.sha256) 固定实测 ELF 与历史源码包。
`durability-audit-measured-elf-and-source.tar.xz` 是从 h86 取回的三个原始实测 ELF、
实际构建的三套源码与锁文件、原始构建脚本以及 ELF 头和 build ID。
解包后运行 `sha256sum -c measured-elf.sha256`。此前预跑中的 v2 ELF 已被正式构建覆盖，
预跑结果及其原始 SHA-256 继续单独保存。
`durability-historical-source-overlays.tar` 含上一轮的基线归档、直接 COW、合批 COW、
独立 AOF 的原始源码包和构建脚本。两个资产由 GitHub 研究归档草稿保存。
正式实测源码归档对应 `793dddd0ec913965f89909470ccd2a28c7904d4c`。后续 CI 修订将
四路前驱解析的固定长度切片改成数组切片，并等价改写一个测试的布尔断言。单路 AOF v2
源码、记录格式及实测资产沿用归档版本，性能数据保留原有构建身份。
