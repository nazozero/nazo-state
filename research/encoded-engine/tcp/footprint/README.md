# TCP 小工作集驻留与条件更新

本地实验使用 Rust 1.100.0、Linux x86_64、ext4、固定 0–3 核的服务器和固定 4–7 核的四连接客户端。每个进程服务前后分别读取 /proc/PID/smaps 和 smaps_rollup。server 是服务 ELF 的全部映射，anon 是 inode 为零的映射，other 是其余映射，pss 是 rollup 的 Pss。逐映射的整数 KiB 之和会受舍入和两次读取间进程状态变化影响。CPU 纳秒来自采样时仍在运行的服务线程 schedstat 之和，包含预热。

三个本地服务器的 SHA-256 如下。

| 臂 | SHA-256 | GNU size text 字节 |
|---|---|---:|
| main fa058c81 | 6ce97e4da717c39b3d331fd566ea2f4f071813e172b91753a8c907597e9ae2b7 | 1,214,936 |
| #133 b100afcb 的原服务 | d9852136d4cb8df6057cc3ee2d6960930bc64fb62bee62c8cd042a4686cf405f | 1,528,425 |
| 基于 b100afcb 仅删除紧凑表专用条件更新路径 | 5f3ae080cf4c41cb6688848c62703af66b2e052ed27b94736c9be52b7d51df79 | 1,269,021 |

本地候选删去 Table::update 的紧凑表回调分支、Compact::update 及专用的 Spill。条件更新复用锁内已有的 locate、put、remove。旧路径在八种物理宽度中分别展开用户回调和变更发布。删除专用路径后可执行文件的 GNU size text 项减少 259,404 字节。该项包含只读数据。单个函数、磁盘文件大小和实驻指令页分别衡量不同成本。

[本机已读取的逐进程记录](local-observed.csv) 保留两轮基线诊断的 12 行、一次三臂完整轮换的 9 行及下一轮在中断前另行读到的 4 行。每行短、长面板分别有 1,024、8,192 次计时 SET，另有每连接 32 次预热。每次均核对应答。长面板中同一热键的 Memory、Write 持续变更 16 KiB 负载，Sync 重写同一值。安排六轮时本地执行环境离线，这些数据只支持有限结论。

| 长面板第一轮 | main 进程 PSS KiB | 原 #133 | 删除分支 | 原 #133 至删除分支 | ELF 映射变化 KiB |
|---|---:|---:|---:|---:|---:|
| Memory | 1,541 | 1,705 | 1,585 | −120 | −116 |
| Write | 1,326 | 1,730 | 1,610 | −120 | −104 |
| Sync | 1,716 | 2,057 | 1,873 | −184 | −176 |

短面板两对 Memory 的匿名 PSS 在 main 和原 #133 相同，进程 PSS 差额主要对应文件映射。Write 还出现匿名 PSS 差额。第一轮三臂中，删除分支后的进程 PSS 仍高于 main。第二轮的原 #133 和删除分支 Sync 分别耗时 42.97 和 92.95 秒，且编译任务同期运行；首轮分别为 3.64 和 3.97 秒。保留这些数值，不从该区间推断吞吐或尾延迟优劣。

## 托管复验

将同一编译器、Cargo.lock 和 release 配置生成的三个服务器作为参数。脚本读取当前目录结构中的已有 puts.cc，在源码临时副本中替换固定 CPU 编号以适应 runner 的实际亲和集合。机器有八核以上时沿用四个服务器核与四个独立客户端核。仅有两个核时服务器与客户端共用。identity.json 给出实际分配、ELF SHA-256、客户端与脚本身份和文件系统。

```sh
python3 research/encoded-engine/tcp/footprint/probe.py \
  /absolute/main-server /absolute/prior-server /absolute/candidate-server \
  /absolute/result-dir --scratch /absolute/wal-dir
```

每轮轮换三臂，每个格启新服务器和空目录。默认六轮，每连接 256 次计时热键写。另用一个 Memory 连接执行 32,768 次 INCR，64 个八字节键循环、每批 64 个命令，逐次核对每个计数回复。这一格覆盖了受改动影响的紧凑行条件更新路径。其闭环耗时包含客户端、套接字和应答验证。托管脚本额外记录进程级 CPU ticks，单位见 identity.json。三种模式的热键格继续保存单请求 P99 和 P99.9。结果包括每次采样的 processes.jsonl 和配对 summary.csv。不同主机运行的数据各自比较，运行源码按各自提交归属。
