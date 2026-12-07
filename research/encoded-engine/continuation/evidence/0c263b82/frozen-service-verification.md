# 冻结服务的独立复验

冻结提交 cf3dc2f5aebccfaf4fc9d3841f9d888a5c5d6603，提交树 439203060c8a390c5b03c4bace97ac0065daa75a。源码、Cargo.toml 与 Cargo.lock 对冻结提交的 diff 为空。Linux x86_64，Rust 1.100.0，ext4，release thin LTO，调试信息关闭。编译日志和分树身份随包。

| 服务器 | SHA-256 | GNU size text，字节 |
|---|---|---:|
| main fa058c81 | 6ce97e4da717c39b3d331fd566ea2f4f071813e172b91753a8c907597e9ae2b7 | 1,214,936 |
| 原 #133 b100afcb | d9852136d4cb8df6057cc3ee2d6960930bc64fb62bee62c8cd042a4686cf405f | 1,528,425 |
| cf3dc2f5 | 28be87fd58763d4ddf1d0ac8f411ff1455a452de09ad1b9d3db67cd84527b2ba | 1,284,253 |

冻结 ELF 经第二个干净的独立 Cargo target 从零构建逐字节相同。main 和 b100 也各自匹配上次历史的 SHA。早先混用 Cargo target 使一次 b100 构建得到另一份 ELF（494a…）；excluded-pilot 保留那次观察，与正式比较分开。源路径本身不足以证明二进制身份。

## 真实 TCP 和持久化合同

32 个 epoch/部署模式，Memory、Write、Sync 共 104,448 个修改与读取命令，每个 epoch 都逐键核对 256 个键的值、TTL 及完整状态。Write 和 Sync 各在第 8、16、24、32 个 epoch 后强杀、重开，前3次记在 CSV，末次由驱动在循环结束后核对。26 项 Linux admission 控制全部通过。服务故障套件通过 4 种配置和一次 Write 屏障 EIO，覆盖 pipeline、慢对端、失败后停止发布、其他连接的失败与重开。Write/Sync 中分别发送四组有重复/无重复键的双键命令，每个确认只新增一个完整帧，各 20 项尾截断恢复到前一状态，完整帧 CRC 损坏被拒绝。main 与冻结候选互换启动程序，在 Write/Sync 两种模式和有无 checkpoint 的组合中完成全部 16 组双向核验。

## 三臂进程映射与时延

每轮在一个主机轮换 main、b100、cf3dc2f 客户端及服务，六轮共 72 个新 TCP 进程。四个热键 SET 客户端每人 32 次预热和 256 次计时，值为 16 KiB；Memory/Write 改值，Sync 保持同值。另一格为单连接 64 个八字节键，每批 64 个 INCR 共 32,768 次计时，逐一核对回复。宿主测试的 ELF、进程 CPU、每个映射及总 PSS 均在 tcp-verified。数据在进程完成后采样，每行总 PSS 和各映射的整数相加可能略有出入。比例按同轮计算后取中位数。

| 格 | 冻结/原 #133 耗时 | 冻结/main 耗时 | PSS 对原 #133 的配对差 KiB | PSS 对 main 的配对差 KiB |
|---|---:|---:|---:|---:|
| Memory 热键 SET | 0.992 | 1.028 | −254 | +34 |
| Write 热键 SET | 1.213 | 1.057 | −252 | +28 |
| Sync 热键 SET | 0.955 | 0.968 | −212 | +80 |
| Memory 小键 INCR | 1.071 | 1.100 | −220 | +42 |

四格 PSS 相对 b100 各六对全降。INCR 耗时相对两个对照皆六对全升。Write 热键的冻结/原 #133 P99 为 1.403×，六对中四对升高。冻结/main 的三格热键 P99 依次为 0.946、0.762、0.812，原始范围保留。既有托管 e51fb83d 及 e2d1d359 的 Memory INCR 对 b100 耗时为 1.043×、1.048×。三次结果均应保留。孤立的服务启动 PSS 及短面板不能证明多日稳定性或全面性能领先。

## 锁与行布局复核

冻结代码保留内部 Table 64 字节对齐；分片自身继承 64 字节对齐。真实 ELF 的 ByteStore::new 用 posix_memalign(64, 320*n) 分配分片数组，重复核对了与此前单因素外层改动相同的实际步长。反汇编及三臂文件截面见 elf-layout.txt。

另将冻结库的嵌入式应用与只调整外层对齐的同合同应用作三臂六种次序的长样本交叉复核；每进程四调用者、4,194,304 次操作，共 108 个新进程。基线应用及相同基线重复的 SHA 为 9f3fb2a454011915e0affb3609938f53185dce9386d6950b7a57cadef4782738，ELF 已收入 service-lifecycle.tar.xz 的 elf/outer-embed。冻结应用见本包 elf/embedded。共享8字节键读取耗时、线程 CPU 和抽样 P99 配对比为 0.989、0.936、0.969。不同工作集的负面结果在 lock-confirm 中；这个对照同时含两次冻结源之间的其他修改，无法据此单独量化缓存一致性流量。正式结论支持外层对齐的固定存储收益与这些正确性资格。小键 INCR 和与 main 的进程驻留仍有差距。

复现使用冻结仓库 research/encoded-engine/tcp 的 cross_version.py、churn.py（32 轮）、transaction_reopen.py 和 footprint/probe.py，以及服务 tests/linux 下的 admission.py 和 write_contract.py。嵌入式驱动及同源码编译方法见本包 drivers 和 service-lifecycle.tar.xz。
