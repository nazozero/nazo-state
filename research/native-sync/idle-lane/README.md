# 忙碌 WAL 归属的短因果检验

此前 V2 的两个活跃调用者如果初次使用取得相同余数，即使有三个空闲 journal，仍会竞争一个 WAL。当前实验保持业务键、256 个内存分片、四条持久日志、原事务帧、前驱见证与真实同步不变。只有首选 WAL 正在同步时才尝试以 try_lock 借用其余空闲 WAL。该查找不带着一个锁阻塞获取另一个锁。所有完成票据及本地前驱仍属于实际写入的 WAL。第二种模式让线程下次优先使用刚成功取得的 WAL，TLS 不持有任何数据库引用。

EPYC 新容器上，两名活跃线程的键空间相同且独立，先串行启动八线程使归属可复现。原冲突时实测只增长一个文件，借用后增长两个。第一种策略的四对吞吐中位 **1.629×**，CPU/op **0.944×**；原先已经分开时为 1.007/1.010。四调用者连续覆盖吞吐 1.009、CPU/op 0.968，但写 P95/P99 为 **1.077/1.072**。八调用者为 1.066/0.925，写 P99 仍 1.038。[48 进程与逐组范围](epyc/paired.csv)

固定住刚取得的归属，在新的三轮三臂同 ELF 中，原冲突对照为 **1.633×** 吞吐、**0.911×** CPU/op。原先独立时为 1.020/0.991。八调用者 1.086/0.957，四调用者 0.990/1.007。八调用者每轮吞吐和 CPU 均改善，四调用者各仅一轮有利。这里每臂四千余写，P99.9 样本不足。它修复了已观测的资源映射问题，但未取得所有负载上的采用资格。[54 进程与范围](follow/paired.csv)

两个实验均运行普通恢复、ACK 依赖丢失和 CRC 故障用例，未改变见证 V2 已公开的共同回滚分叉限制。[首次调度故障收据](epyc/loss.json) · [线程随动故障收据](follow/receipt.json)。源码分别为 8dccee2 和 4ed1600，位于 [研究分支](https://github.com/nazozero/nazo-state/tree/research/c-witness-follow-idle)。可跑完整集的研究功能由 Cargo 的 worker-wal 特性显式启用。运行时 NAZO_STUDY_IDLE_LANE 用于在同一 ELF 内测某一种归属策略。第一个 ELF 只实现 0/1；第二个 ELF 实现 0/1/sticky。零值均为原始 V2 调度。

重放时用相应提交的 Cargo.toml、Cargo.lock、src、crates、tests、examples、acceptance、research/parallel-batched、rust-toolchain.toml 和 README.md 生成前缀 idle/ 的 idle.tgz。以 run.py、prepare.py、remote.sh、../worker-binding/sparse.rs 为 STAGE/idle-tools，执行 `bash STAGE/idle-tools/remote.sh STAGE`。第二个实验先用 follow.py 从第一个工具目录生成新的 idle-tools，并复制同一 sparse.rs。结果只含每进程汇总，真实命令、ELF 和种子由计划固定。
