# 22eaa49 宽批次索引独立正确性验收

候选 `22eaa49923faa7a34523a95a8ee98c4964da17a1`，逐字节对照父提交 `2e725f98cb84be82e27a05c4b59621288e55a550`。Rust 1.100.0、Edition 2024。交付内容限于范围内的验收测试和收据。

| 项目 | 实际结果 |
| --- | --- |
| 原仓库核心 release 全特性 | 109 通过，0 失败。6 个子进程测试入口标为忽略 |
| #85 固定栈下原生非 Clone 内联所有者 | 36/36 条通过，debug/release、16/64 KiB、1/2/3/4/5/8/31/63/64 位置 |
| #85 全碰撞顺序模型 | 364 序列 × 8 起始集合，2,912 替换、5,824 删除，未提交碰撞哨兵保留 |
| #83 原始 Eq unwind 夹具 | 第一次找到已存在键，第二次 Eq 受控 panic。两位输入所有者析构期间，独立读者均看到原值和原始期限 |
| #83 原始 Sync 快照夹具 | 同分片与有正证据的跨分片各 4,096 次并发快照以及 259 个校验通过的 WAL 帧，重开验证通过 |
| 真实软件 WAL 故障 | replace/remove 各 6 条全部通过。头/部分写 ENOSPC、真实 sync 后 EIO、部分写 SIGKILL、真实 sync 后 SIGKILL、ACK 后 SIGKILL。12 条恢复前后 WAL 长度、尾长、完整帧数和 SHA-256 与 #83 逐项一致 |
| 128 槽索引环绕和原位所有者 | 初始槽 127，测试低七位相同但完整散列相异的跨分片键，以及完全同散列、一分片的键。64 个不同键和混合重复键均通过。校验已存在等价键保留原键对象，新键带最后等价对象，末次值的原始堆地址未变。每种形状 704 位创建的所有者（含查询对象）最终各析构一次 |
| 宽批次 Hash/Eq unwind | 替换和删除分别执行 Hash/Eq 受控故障，共四种。在已经换位后触发选定的 Hash 或 Eq panic，已有记录、对象和地址一致，全部输入恰析构一次 |
| 64 位置 Sync WAL | 3 帧、825 字节，顺序为键首现顺序，序列化输入对象采用最后对象。候选与父提交全文件逐字节相同。重开并改为一分片后 35 项恢复结果一致 |

继承 runner 及模型、栈探针来自 `720036c53340fba254305dccbda3e878772e297b`，原生 Eq 与 Sync 消费者来自 `284f1bad69a230b2be27b42e7272f3d406a1f60e`。按冻结版本原样执行，未复制历史结果冒充本轮证据。原仓库测试覆盖 TTL 可见性以及期限清除、过期删除计数、提交失败和析构锁外进展。 [#85](https://github.com/nazozero/nazo-state/pull/85) [#83 的固定证据](https://github.com/nazozero/nazo-state/commit/284f1bad69a230b2be27b42e7272f3d406a1f60e)

源码检查时，索引只记录固定的首次路由位置。重复命中换入的是完整最后对象，槽和路由散列仍指向同一逻辑键。首次键移动只发生在已处理前缀边界，未读取的输入位置不被触及。哈希冲突时仍查 Eq。容量 128、最多 64 个槽被占，起点 127 在新增夹具里强制发生回绕。编码、锁顺序和同步路径由原实现负责。哈希故障用例故意违反公开 Hash/Eq 不 panic 的约束，结果仅说明该测试触发的展开边界。

本轮通过限定的原生正确性验收。WAL 试验运行于 Docker/WSL2 Linux overlay，注入只作用到自己的测试子进程。真实同步及真实进程退出是软件边界证据，物理掉电未测。性能与候选采用由独立的阶段性决策处理。

## 复现

仓库需拥有以上四个 Git 对象、冻结 Rust 工具链和依赖缓存。在 Linux 使用测试目录运行 `bash research/engine-kevy/qa/replay.sh /tmp/nazo-index-qa-new`。第二个参数可指定文件系统上的独立数据目录。继承工具使用真实 WAL、LD_PRELOAD 注入及子进程 SIGKILL，需要 Python 3、C 编译器和 findmnt。脚本把额外测试放入独立源码副本，生产工作树只用于提供冻结对象。

- [继承收据及源身份](results/inherited/receipt.json) · [故障逐项证据](results/inherited/faults.json) · [全特性测试](results/release-summary.txt)
- [新增候选日志](results/candidate-formatted.log) · [父提交 WAL 日志](results/parent-formatted.log) · [宽 WAL 字节指纹](results/wide-wal-sha.txt) · [测试 ELF 和源码指纹](results/wide-elf-sha.txt)
