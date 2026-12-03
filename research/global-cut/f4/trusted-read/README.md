# 可信输入 Memory 命中读

复用 #96 已交付的实例级选择。当前问题是八分片条件下，上一面板的普通读差距能否仅靠可信键合同消除。此组只接受调用者控制的键和负载。生产默认 RandomState 及生产源码保持原样。

三台容器同一 ELF、Kevy Embedded 7.0.0、FoldHash 0.2.0 fast，各格六个非逐笔计时配对及六个独立时延配对，共 192 进程。八格中 Nazo 的绝对吞吐中位五格较高，配对比的中位六格较高。单调用者的四格均有收益。四调用者 4,096 键、64 B 值分别为 59.33 / 64.04 Mops/s，Nazo 0/6 胜；4 KiB 值为 54.50 / 58.35 Mops/s，Nazo 1/6 胜。另一个容易误读的格是四调用者、256 键、4 KiB：绝对中位 66.71 / 67.06 Mops/s，逐轮配对中位 1.046。更换哈希合同仍不足以解决全部读取差距。

在 ../bench/drivers/harness 的新副本运行 `python3 prepare.py HARNESS`，将当前目录的 Cargo.lock 作为该副本锁文件，其兄弟目录 prod 为 a71b8e24 的生产 crate，再运行 `cargo build --release --locked --bin panel`。在各机相同空目录放入编译出的 trusted-panel、run.py 及 ../bench/drivers/memory.py，写入此次 ELF 的 `sha256sum trusted-panel > trusted.sha256` 后分别执行 `python3 run.py HOST`。归档中的 trusted.sha256 是计分 ELF。运行 `python3 reduce.py` 可直接从 rounds.zip 生成 [绝对与配对表](comparison.csv)。此次新建二进制的代码布局与原默认二进制不同。不能用两次运行间的差额单独定价哈希。
