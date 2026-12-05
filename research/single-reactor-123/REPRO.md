# 复现实验
基线 db1831d46f65b001a3dc6b81d96d0e9117239ab2 与最终候选 e9c2bb6837fd98fee5b022b5b5f7fc761f526510 通过 Rust 1.100.0 的 --locked --release 构建。历史固定主线 ELF 856269d4e2a10e561ca7d58f62e7f6bf9228192338934b535df0a7a3f95ae765；候选 4b784152a2e554657609e5890c3a6dd63f1696979a766ef8e97141d4d2d1f8f1；Kevy Server 官方 v7.0.0 的 Linux ELF 0e3ef5660d98bf715822abb73a380fcac1ecc4bd091fea74c47f1af0630fbf0b；meter 2ee9c3c283612a3bf3ce66b4d0b30bbd2d73a8c4cbed8da93f9de23481c23366。每条命令包括生成的二进制内容、RESP 回包检查与计时后终态校验。未给功能不支持的负载授予等价吞吐。

两台 x86-64 EPYC 9K65 容器，每台 CPU 配额 8 核。gb1 的服务/客户端四核集合为 359,360,361,366 / 362–365；bfk 为 376–379 / 380–383；单核单连接分别取各集合首核。共同驱动、同机轮换、Linux TCP 回环。bind 与客户端数等参数见 common261.py。单核/多核指服务预算，负载生成器另行绑核。

在同一目录放置 measured（基线）、try278（候选）、kevy-v7.0.0-x86_64-unknown-linux-gnu/kevy、meter。common261.py 与 grid.py 为上轮驱动。对每台分别执行以下命令，HOST 取 gb1 或 bfk。每个运行输出唯一 JSONL，重复实验应使用新目录。

```sh
python3 diag278.py "$HOST"
python3 panel278.py "$HOST" focus try278
python3 panel278.py "$HOST" formal try278
python3 idle278.py "$HOST"
```

无探针正式面板与诊断分开。wire278.py 的独立驱动只在真实命令循环内打开共享计数开关。wire.c 只对服务使用 LD_PRELOAD，采样读取完成至同线程同 fd 首次发出回复前的时间，包括解析、命令执行和编码；不能精确拆分三者。对同一帧分别记录读写次数、字节数、epoll 是否允许阻塞。普通正式测量不加载此探针。

```sh
cc -O2 -shared -fPIC wire.c -o wire278.so
rustc --edition 2024 -O meter278.rs -o meter278
python3 wire278.py "$HOST"
# 两台 JSONL 汇集后
python3 summarize.py try278
python3 report.py
```

完整 release workspace 测试在 gb1 运行。初次 CI 因未更新冻结源码清单失败，已经随最终提交修正。分支 push CI 另一次在独立分片持久化库的 checkpoint_restores_one_instant_of_a_cross_shard_write_history 报 checkpoint archive in use。该测试直接调用持久化库，不启动或依赖本次修改的服务 reactor。真实执行的失败记录保留在 GitHub Actions。
