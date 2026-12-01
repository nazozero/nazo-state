# 非日志持久化的物理下界

基线 af3f425c13d345e168eddb91dec60ee53baee237。研究位于 [#74](https://github.com/nazozero/nazo-state/issues/74)，与 S 的 #49 并行。研究桶使用独立 Cargo workspace。普通内存实现与生产模块逐字节继承基线。编译用 Rust 1.100.0、Edition 2024、ThinLTO、1 个 codegen unit。

## 合同和下界

- 一旦应答成功，恢复状态须包含该效果和它依赖、且尚未被后续操作覆盖的效果。可恢复的输入顺序可能有多种合法线性化；无依赖的操作可以分别确认。
- 若给定旧状态有 M 种可区分的下一状态，持久表示至少要有 M 种可分辨的决定，逻辑下界是 ceil(log2 M) 位。设备写入量还受页/扇区、文件系统元数据、FTL 或远程复制约束。逻辑位数与 NAND 实际字节分别评价。
- 在一般可撕裂的介质上，更新必须保留一个可恢复的旧状态，直到新数据和选择它所需的证据都可恢复。多键决定可以是全范围设备原子写、同一条带校验记录、可验证根，或所有相关部件都认可的提交见证。WAL、全局队列、全局顺序、锁和 checkpoint 都是可选的实现。
- 在没有持久原生内存或设备事务的普通文件上，成功应答之前至少要跨越一次由接口承诺的持久边界；一次边界可以涵盖多笔已经就绪的写。这是因果依赖，不能推出每笔必须单独 fdatasync。
- 任意 Rust 值可能有指针、内部分配、无效位模式及升级差异。稳定而已经编码的值可以直接持久化；通用 V 仍需受约束的稳定表示、重建和校验。可借用字节来自 mmap 的情况下，还须保证映射存活、写时复制与回收不破坏借用。mmap 负责寻址，MS_SYNC/平台保证负责持久性。Direct I/O 改变缓存路径；设备原子写只提供其实际支持范围内的撕裂保护。

[Linux fsync 和目录要求](https://man7.org/linux/man-pages/man2/fsync.2.html) · [Linux ext4 设备原子写](https://docs.kernel.org/filesystems/ext4/atomic_writes.html) · [SQLite 写入假设](https://www.sqlite.org/atomiccommit.html)

## 选择空间

| 架构 | 主要受益 | 真实代价与验证 |
|---|---|---|
| 追加 WAL | 改动尺寸、顺序写、自然合批 | 文件增长、回放和复写。预写满对照可剥离分配/增长成本，同步和有界回收仍要计入。 |
| LMDB / bbolt 式 COW | 已物化树、读取可走映射、无逻辑重放 | 页路径复制、freelist、活跃只读者延迟回收。严格提交包含数据与元页的持久化，不使用弱化同步选项。 |
| 固定槽影子状态 | 位置已知，版本有界，恢复与更新历史无关 | 全页根更新、稳定键域、三份物理地址空间、一次集中决定；仍需核对完整写、回收和冷恢复。 |
| 独立持久记录 | 无共享决定时可独立确认 | 适用于单键或没有跨记录读取依赖的事务。多键需共同可恢复决定，并管理记录何时能消失。 |
| 直接原地持久状态 | 少写一个版本和定位元数据 | 普通文件没有全范围原子保证。必须以已经验证的设备原子写单元覆盖整个原子集合，或引入旧状态/独立可恢复决定。 |
| mmap / Direct I/O / io_uring | 可能减少拷贝、系统调用或调度等待 | 映射同步、地址/长度对齐、页回收、设备队列和错误处理仍计入。当前 setup 返回 EPERM，没有合格的原子写设备接口。 |

[LMDB 严格同步选项](https://github.com/LMDB/lmdb/blob/mdb.master3/libraries/liblmdb/lmdb.h) · [bbolt 两阶段提交和回收](https://github.com/etcd-io/bbolt/blob/main/README.md) · [SQLite WAL/FULL](https://sqlite.org/wal.html)

## 候选

ShadowStore 使用基线的有类型 Store 和分片锁。键是显式稳定的有界 u64 ID，值 V 保持 Serde 约束的原生类型。公开 read、prepared read 和所有权删除仍借用或转移内存对象。没有在内存查询路径解码磁盘记录。保留绝对过期、条件插入、删除及多键原子更新；键域、编码尺寸及 Linux 文件接口是研究范围，超限显式报错。

两个独立 4 KiB 锚块各持一个 epoch、当前槽选择和 BLAKE3 Merkle 根。每个逻辑键有三个页对齐的候选位置。旧锚所指记录保持不动。更新写未被两个锚引用的位置，更新根，一次 fdatasync 后才允许内存发布和成功应答。删除在根清空选择。插入、删除、TTL 和覆盖共用这条路径。没有后台线程。前两个版本的引用被更新替代后，槽位会重用；文件逻辑大小固定，已经分配的块保留，不归还给文件系统。

恢复先核验两个锚，按 epoch 从高到低选择引用集合经过验证的状态。当前记录集合验证通过才运行应用反序列化。重开会重新同步文件和目录边，再允许槽复用；这防止遗留在页缓存中的合法未确认根被当作已达持久介质。读取和恢复接受相同类型 schema。恢复会在短时间同时持有编码缓冲和已重建值。

推导假设已经成功同步的未写范围在崩溃后保持完整，下次提交写范围可能乱序和撕裂。校验能识别无完整引用集合的较新根，选回仍完整的旧根。在实际介质事后破坏已确认记录时，较新残缺根与尚未确认写的根可能无法区分。生产 WAL 对完整但坏 CRC 帧报告错误，候选的一次同步回退策略可能较早恢复。在有位腐败故障合同的比较里，这是未取得等价证明的边界，阻止采用。独立确认见证、先同步数据再发布锚或可证设备原子性可以收紧一部分界限，但都有新增成本。软件故障和 SIGKILL 不证明真实掉电。

## 复现

先以 #71 固定的方式构建两台容器的官方 Redis/Valkey ELF，并保留该研究目录的 panel.py。三者官方 SHA 固定在基线 acceptance/versions.json。保持相同 CPU pin 和公共 timing lock。两个 CNB 的用户态 PMU 均受限，guest XFS 是既有 md0 研究卷。四方对照只在同一挂载上比较，所有写均同步 ACK，Redis/Valkey 计入客户端和服务端。

在独立 Linux checkout 中执行下列流程。SITE=1 使用既有 XFS 研究卷作为完整对照盘，SITE=2 使用其 overlay。脚本所用绝对目录与 #71 保持一致，只有在移植到新环境时才改用对应位置。

```sh
D=/workspace/nazo-physical-cost-20261201
SITE=1
mkdir -p "$D"
P="$D/src/research/74-physical-cost"
cp "$P"/*.py "$P/fault.c" "$D/"
cd "$D"
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 test --release --locked --manifest-path "$P/Cargo.toml" --target-dir "$D/target" --lib
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --release --locked --manifest-path "$P/Cargo.toml" --target-dir "$D/target" --bins
python3 -u device.py "$SITE"
python3 -u extents.py "$SITE"
python3 -u campaign.py "$SITE" smoke
python3 -u campaign.py "$SITE" paired
python3 -u campaign.py "$SITE" tails
python3 -u mature.py "$SITE"
gcc -O2 -fPIC -shared -o fault.so fault.c -ldl
python3 -u crashes.py "$SITE"
```

设备控制和引擎排名分开。一次阶段的工作量、字节数和线程数固定。Rank 不逐笔计时，tail 独立计时并核验 HDR 排序。小样本不报 P99.9。原始直方图留在容器。研究分支保存小型逐轮投影与 SHA。服务器重启、读校验、删除、回收和维护成本各自记录。比较成熟数据库使用库的强同步接口和独立 Python 控制。故障演示在独占临时文件，失败后读取与修改均应封闭；回到旧状态或恢复完整未确认事务由所见介质状态决定。

## 继承

[#42](https://github.com/nazozero/nazo-state/issues/42) 固定原生读、生命周期与强持久合同，普通操作与持久路径分列。 [#49](https://github.com/nazozero/nazo-state/issues/49) 和 [#66](https://github.com/nazozero/nazo-state/issues/66) 给出了设备并行度、实际批量和完整引擎的反例，本研究不复跑。 [#64](https://github.com/nazozero/nazo-state/issues/64) 与 [#71](https://github.com/nazozero/nazo-state/issues/71) 固定官方四方 Sync 单键对照和正确性。 [#67](https://github.com/nazozero/nazo-state/issues/67) 的 Queued、Write、Sync 分为各自合同，提前确认不进入强同步排名。 [#73](https://github.com/nazozero/nazo-state/issues/73) 的暖机排空和连续 FIFO 保留两种口径。 [e32492b5](https://github.com/nazozero/nazo-state/commit/e32492b59e52561865aba2bfe9fa3897901f059d) 修正低速栅栏不早于名义边界，并提供实际就绪与 ACK 的严格开放驱动，本轮的闭环结果不冒充开放负载能力。

## 已固定结果和剩余边界

[全部表](evidence/RESULTS.md) · [逐轮](evidence/rounds.jsonl) · [源码与设备身份](evidence/identity.json) · [摘要](evidence/SHA256SUMS)

数据由签出 73aaca4 的相同候选实现产生。第一版小规模预跑在补上嵌套目录边同步和已验证数据的解码错误封闭后停止，排名只使用通过最终版本冒烟后的轮次。测试补件不进入性能 ELF。按 S 的反例实测了热键多次覆盖耗尽三个位置之后原双键事务的冷键仍能重开，热键删除后冷键同样保留。S 的投影回收撤回案例和撕裂/损坏同像论证是采用边界。[S 冷键和损坏反例](https://github.com/nazozero/nazo-state/issues/74#issuecomment-7306042860) · [S 投影回收撤回](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7306082180)

附加诊断在第二台运行。

```sh
gcc -O2 -fPIC -shared -o ioprobe.so ioprobe.c -ldl
python3 -u ioprobe.py
python3 -u cold.py
```

从两台分别保留已验证的精简投影即可核对证据。重做测量时，原始直方图还可按本 Issue 中的 seal.py 校验。逐轮精简数据已经包含生成表所需字段，在仓库的 research/74-physical-cost 下运行 python3 analyze.py 会复算结果。需要 GNU/Linux 来运行候选。镜像的 Windows 工作区仅用于打包与 GitHub 发布。

回收模型的前提是本持久文件的访问者遵守文件锁。BLAKE3 用于内容完整性检测；攻击者能任意替换整个文件时没有认证承诺。与生产相同，回调不重入，外部别名及内部可变性不属于事务隔离和持久回滚范围。序列化 Err 不发布数据，已拒绝的原生值及回调结果在 Store 释放 guard 后析构。直接 serializer panic 在 I/O 前展开，回调和析构的平常契约仍适用。

实验中的 256 个逻辑键容量小于格式上限 4,008；有界值长度在创建时固定。重开工作与槽数和当前活值有关。没有把历史成本转入后台重放。代价是活值编码、根的全页写、固定保留空间和共享提交点，都已计入。冷重开测到 Linux 页缓存无驻留，guest 以下的缓存仍由设备和平台管理。
