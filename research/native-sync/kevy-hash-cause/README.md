# Kevy 公开 Memory API 的哈希替换实验

四调用者、65K 键命中时，官方 Kevy 7.0.0 对当前 Nazo 的吞吐为 1.354 倍、CPU/op 为 0.718 倍。将 Kevy 公开路径中的字节哈希换为与 Nazo 一致的 `RandomState::hash_one` 后，改造臂对 Nazo 的吞吐和 CPU/op 变为 0.993 与 0.979 倍。该组同 ELF 替换使吞吐降至原哈希分流对照的 0.715 倍，CPU/op 增至 1.362 倍。相对 Nazo，随机臂三轮吞吐范围为 [0.897,1.447]，CPU/op 为 [0.708,1.105]，稳定的领先消失。该干预包含两次哈希的替换、随机状态访问及键位置变化，现有数据无法进一步拆分 SipHash 指令的单独成本。

小表命中也对替换敏感。8K 键随机哈希诊断相对 Nazo 吞吐 0.871 倍、CPU/op 1.162 倍。65K 缺失原官方已经落后，随机哈希使改造臂对 Nazo 的吞吐比降至 0.655 倍，CPU/op 为 1.525 倍。65K 80/20 正式官方领先，随机克隆落后，同时阴性对照相对原官方已有 0.867 倍吞吐和 1.153 倍 CPU/op。对混合格只用同 ELF 原哈希分流和随机模式之间的差值估计干预，不把原官方到克隆的全差额归于哈希。[七项指标和逐轮范围](TABLES.md)

## 实际执行路径与约束

- 官方 Kevy 借用读取由 `Store::get_with` 走共享分片锁，再调用 `Store::get_shared_with`。这里的 `Store.map` 是 `keyspace_map::Keyspace` 包装的 `KevyMap<SmallBytes,Entry>`。代码库另有 SegMap，该调用未经过它。隔离观察中，256 分片执行 32,768 次字节哈希对应 16,384 个公开调用，单分片执行 16,384 次，对命中和缺失均成立。[Kevy get_with](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs#L105) · [实际 Keyspace](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/keyspace_map.rs#L21)
- 两次哈希分别处于 `shard_idx` 和 `KevyMap::find_by_borrow`。单分片的路由直接返回 0，非空内表继续哈希。二者均调用 `KevyHash for [u8]`，都被本次替换覆盖。两层继续各自计算，未复用哈希。Kevy 的分片索引和内表起探均用各自掩码的低位。Nazo 单次计算后用中部位索引分片，内表直接使用已经算出的哈希。指纹、冲突和实际探测长度的份额未被单独测量。[分片路由](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard.rs#L39) · [内表](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-map/src/map_keyed.rs#L306)
- 原官方与 Nazo 共用 `/eng/final1-accept`。两个干预臂共用新的同一个 ELF 和 OnceLock/运行时分流。阴性保留 Kevy 正常字节算法，随机臂对真实借用的字节 slice 调用 `hash_one`。次数 ELF 的每个进程用一份随机盐检查 16 字节数组、它的借用 slice 和所选哈希函数结果，65K 格逐项检查 131,072 个实际键。Nazo 的生产源码、随机状态和默认构造器均未修改。绝对官方结果只来自原版 ELF。
- 隔离克隆只接收 Memory。两臂每次都从全新状态构造，使用实际公开 API，完整验证最终键值。随机盐从 Rust 默认随机源产生，具体盐不固定。此替换会改变该克隆的分片和表内位置，因此不能用在官方现有持久目录。未对官方布局写入或做迁移。热点开环工具与当前闭环的协议和时间边界不同，本轮保持既有均匀面板。

## 复跑

使用 Docker 的 `/eng/final1` 归档和 `/eng/final1-accept`。Rust 1.100.0 / Edition 2024、离线 Cargo.lock、官方 `kevy-embedded=7.0.0`、`default-features=false` / `core,persist`。编译采用原 release ThinLTO 和一个 codegen unit。环境是 Intel i7-14700F 的 WSL2 虚拟机、overlay、10–21 有效 cpuset、固定到 10、12、14、16、18，cgroup CPU 无硬配额。内核宿主与 SMT 负载不可从该容器完全验证。[环境及实际 ELF](environment.txt)

把脚本放在独立的 `/eng/kevy-hash-cause`。这里的源码读取锁定官方 crate 路径。复跑若改主机 CPU 编号，生成自己的新收据。

```bash
cd /eng/kevy-hash-cause
date -u +%Y-%m-%dT%H:%M:%SZ > prepared-at.txt
python3 prepare.py
taskset -c 10,12,14,16,18 cargo +1.100.0 build -j 5 --locked --offline --release --manifest-path source/bench/Cargo.toml --bin acceptance-closed --target-dir "$PWD/build"
cp build/release/acceptance-closed study-accept
taskset -c 10,12,14,16,18 cargo +1.100.0 build -j 5 --locked --offline --release --manifest-path source/bench/Cargo.toml --features hash-study-count --bin acceptance-closed --target-dir "$PWD/build"
cp build/release/acceptance-closed count-accept
python3 run.py
```

正式 84 个进程全部通过逐键结果核查。最初采集器使用了过期的 CPU 字段名，计数进程还触碰了名义 1 ms 的时长地板。该收据保留在容器的 `measure-collector-invalid`，未进入统计。修正后全部 84 个进程重新执行；出表时从历史进程 ID 复算缺失的轮号，原正式逐轮不变。当前 `run.py` 显式保存轮号以便独立复跑，实际测量协调器在 `executed.py`。[预注册](PLAN.md) · [源码、ELF、配对](summary.json) · [逐过程数据](rounds.jsonl)

