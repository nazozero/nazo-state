# 新 EPYC 容器的定向校验

三个独立开发容器暴露 AMD EPYC 9K65，均为 Linux x86-64，8 个允许的逻辑 CPU、8 核时间配额、16 GiB 内存、工作目录 overlay。CPU 亲和范围分别为 112–119（Sync）、279–286（Memory）、159–166（删除和 WAL 路由）。三处打开用户态硬件周期事件均返回 EPERM。CPU 号和配额不能证明物理独占。与 Intel/WSL 的差别还包括内核、文件系统、工作线程绑定与宿主干扰，不将两地差值单独归因于 CPU 厂商。

完整组合 63c27c6d 与官方 Kevy 7.0.0 的 216 个新进程面板含两种 Nazo ELF 和官方参照。六轮配对，每一吞吐臂固定 1,048,576 次，每一独立全量计时臂固定 524,288 次。所有 Oracle 均通过，RSS/PSS 计整个带相同夹具的进程。

| 操作 / 调用者 / 值字节 / 键数 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | P99.9 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 命中 / 4 / 64 / 65536 | 1.023 | 1.011 | 0.975 | 0.976 | 0.899 | 0.884 | 0.851 |
| 缺失 / 4 / 64 / 65536 | 1.407 | 0.714 | 0.976 | 0.976 | 0.768 | 0.640 | 0.657 |
| 命中 / 4 / 4096 / 8192 | 1.116 | 1.014 | 0.985 | 0.985 | 0.850 | 0.796 | 0.841 |
| 命中 / 1 / 64 / 8192 | 0.994 | 1.006 | 0.903 | 0.882 | 0.901 | 0.842 | 0.916 |
| 80/20 / 4 / 64 / 65536 | 1.078 | 0.929 | 0.973 | 0.971 | 1.145 | 1.118 | 1.091 |
| 覆盖 / 4 / 4096 / 65536 | 1.248 | 0.797 | 0.998 | 0.998 | 0.921 | 0.937 | 0.904 |

比值为 63c27c6d / 官方。普通 65K 命中在 Intel 完整面板为 0.796/1.255，在这里为 1.023/1.011。未命中和大对象覆盖的优势在两地复现。80/20 的吞吐排序会变，EPYC 三个分位数均有代价。[绝对数、范围及优势轮数](memory/paired.csv) · [删除成本](../delete-clock/README.md)

## 复跑

Linux、Rust 1.100.0、Edition 2024，准备同一源码对象的 git archive。run-memory.sh 使用 parent.tgz（前缀 parent/，63c27c6d）与 lazy.tgz（前缀 lazy/，8b314be9）；run-clock.sh 另取 720036c5 中的 memory/native.rs、memory/panel.py 并保留完整仓内路径为 fdriver.tgz。将上级 native_panel.py、build_route.py、observer.patch.gz，分别按脚本需要放入全新 staging。每个 tar 均包含原 Cargo.toml、Cargo.lock、rust-toolchain.toml、src、crates、tests、examples、acceptance、README.md。将本仓库的 delete-clock/{build-proof.sh,confirm.py,proof.rs,clock.c,finite.py} 放入 staging/delete-clock。为各脚本提供本环境可用的 CARGO_HOME、RUSTUP_HOME（执行时为 staging/cargo、staging/rustup）。对相应入口运行 `bash run-memory.sh STAGE` 或 `bash run-clock.sh STAGE`。新清单和聚合行保存在 STAGE/results；运行本目录 summarize.py 可从归档逐轮数据重算比较表。Sync 均在另一个容器以 run-sync.sh 测量，参见 ../../native-sync/witness。
