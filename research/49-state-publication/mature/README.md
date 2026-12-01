# 成熟写时复制控制与真实 DurableStore

同一 release/LTO Rust 1.100.0、Edition 2024 可执行文件，调用未改动的 Nazo-State `af3f425c13d345e168eddb91dec60ee53baee237` 和 LMDB 0.9.33 C API。LMDB 源码来自 [Kevy 的固定 vendor 目录](https://github.com/goliajp/kevy/tree/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/bench/embeddedgate/c/vendor/lmdb)，开库 flags=0。输入文件逐项哈希见 SOURCES.sha256。Nazo 的原生读取仍借用 `&Vec<u8>`，LMDB 的只读事务直接访问映射中的值。

## 同一工作量和故障边界

每笔严格确认的调用观察两个键已有值的长度与头 8 字节，设置第一键，设置或删除第二键。键对随轮次换搭配。应用在两臂用同一算法构造拥有所有权的变化字节，Nazo 可移动 Vec，LMDB 在写事务内复制它；公共调用返回后校验上一代，最终两次重开逐键检查**全部字节与应缺失的键**。每 caller 自有 128 个主键与 128 个次键，逻辑键互不交叠，Nazo 的分片仍可能相撞。1 与 4 caller 的总键数及每键覆盖次数不同。两臂的随机化比较是在同一 caller 数、值长、轮次内配对。两端均包含输入构造、线程启停与验证。绑定到相同 4 个 guest CPU 的集合，worker 可在集合内迁移。

主面板 40 个无逐次计时的进程，5 轮×2 caller 档×2 值长×2 引擎，每进程 4,096 笔事务。尾延迟另用 8 个进程，4 caller、每进程 16,384 笔、每组两轮。总计 294,912 笔，其中主面板 163,840，延迟面板 131,072。闭环交易对照独立于 #73 的排空暖机开放测量。P95/P99/P99.9 均归档；每一尾部进程 0.1% 仅约 16 笔，不能认证 P99.9 或对争锁、调度、介质作因果归因。每轮逻辑键覆盖不同于真实应用长跑。

`work_ns` 含所有 worker 的工作、输入构造和逐次旧值检查。独立取进程 CPU。关闭数据库 → 不压缩重开 → 全量校验 → Nazo 执行一次公开 checkpoint（LMDB 事务已维护 freelist，高水位保留）→ 再关闭重开、全量校验。全生命周期含以上阶段及 setup。所用文件系统页缓存是暖的。`rss_kib/pss_kib` 来自写结束后的 smaps_rollup 单点；st_blocks 包括 LMDB 的 lock 文件；write_bytes 是 /proc/self/io 的进程归属计数，不能推导真实介质写放大。未包含长存 reader 或冷启动的性能，也未按固定 wall time 外推持续容量。每个持久库目录由夹具创建、已存在的父目录作为先决条件，两臂都同步库内名称。本地编译命令与计时使用普通 guest，无宿主侧独占资格。

| caller / 值长 | LMDB/Nazo 配对吞吐 [min,max] | LMDB/Nazo CPU/op [min,max] | 含创建、回收、重开及核验的吞吐比 |
|---|---:|---:|---:|
| 1 / 64 B | 1.404 [1.266,1.606] | 1.226 [0.995,1.701] | 1.411 |
| 1 / 4 KiB | 1.231 [1.149,1.401] | 0.761 [0.657,1.231] | 1.263 |
| 4 / 64 B | 0.591 [0.558,0.725] | 1.741 [1.540,1.859] | 0.588 |
| 4 / 4 KiB | 0.601 [0.506,0.644] | 1.047 [0.703,1.374] | 0.660 |

以四 caller、4 KiB 为例，两臂 Nazo/LMDB 暖重开（第一次）分别为 46.90/0.72 ms，Nazo checkpoint 后再次重开为 5.44 ms。写后 RSS 为 5,400/8,964 KiB，PSS 为 4,702/8,274 KiB。LMDB 主动开库时并未对所有有效负载逐字节做完整性认证。四 caller、4 KiB 的另两轮计时中，P95 两轮中位 1.79/1.84 ms，P99 为 2.99/7.69 ms，P99.9 为 10.45/222.25 ms；驱动未证明原因。数值均为每进程观测，保留两轮及五轮配对明细。

独立父进程按确认逐笔放行，用 SIGKILL 在 12 个切点终止子进程。12/12 重开保留全部外部已见确认并检查所有键；允许最后一笔已发送但未收到 ACK 的事务完整出现。该组均为杀进程，未实施物理断电。另在同一 ELF 的两份库对一个已确认、唯一可定位的存活值做单比特持久修改。Nazo 在 open 时检测 CRC 错误；LMDB open 成功，应用全值校验发现变化。见 ../integrity。健康介质上的双键成功确认提供共同对照，错误合同、数据表示与一般原生类型另行验收。

固定版本 [单写者](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/bench/embeddedgate/c/vendor/lmdb/mdb.c#L2809-L2820)、[数据页和元页提交](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/bench/embeddedgate/c/vendor/lmdb/mdb.c#L3714-L3737)、[元页同步文件描述符](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/bench/embeddedgate/c/vendor/lmdb/mdb.c#L4293-L4297)、[长读事务与页复用](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/bench/embeddedgate/c/vendor/lmdb/mdb.c#L2151-L2168)。

## 复算和复现

先从 `results/runs.csv` 无需重跑即可复算 `results/summary.json`。该 CSV 保留每个进程的原始聚合值。收据没有逐个请求的延迟轨迹。需要重新测量时，安装 Rust 1.100.0、C 编译器及锁定依赖，准备上述两个固定 checkout，再指定真实挂载下的临时工作目录。构建脚本将基线和驱动复制到指定的空构建目录。

```sh
python3 summarize.py | cmp - results/summary.json
NAZO_SRC=/path/to/nazo LMDB_SRC=/path/to/kevy/bench/embeddedgate/c/vendor/lmdb BUILD_DIR=/tmp/layout-build bash build.sh
python3 run.py /tmp/layout-build/engine/target/release/layout /path/to/mount/scratch /tmp/layout-results
```
