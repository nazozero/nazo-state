# #139 后的读路径、删除与分道 Checkpoint

基线为 `aa7161d0`。Linux x86-64、AMD EPYC 9V74、Rust 1.100.0、仓库 release 配置。WAL 和 Checkpoint 使用 ext4。结果按完整消费端或服务进程测量，配对时交替启动独立进程。下列命令中的 A、B 表示两个独立的临时检出，各自使用自己的 target。公开 PR 的采用表记录绝对值、对照与未采用方向。

## 嵌入式与 TCP

从候选仓库运行准备程序。它复用之前的公开负载，只改变键宽、批宽或键的命中形状。

```sh
python3 research/full-path-after-139/prepare.py "$A" "$B"
# 分别在 A、B 根目录执行
cargo build --locked --release --example pair_million --example pair_hot --example mixed_expiry
cargo build --locked --release -p nazo-state-server
taskset -c 0 target/release/examples/pair_hot typed 64 2 450000
taskset -c 0 target/release/examples/pair_million batch 450000
target/release/examples/mixed_expiry sweep 128
```

双键随机读取包含 1,048,576 个常驻键。将 batch 改为 mixed、duplicate 或 batch-ttl 可测部分未命中、位置重复和稀疏有效期。pair_hot 支持 raw/typed 与其他批宽。六轮交替。维护消费者将读者和维护线程固定在 CPU 1、0，输出计划、实发、完成时间和检查行数。idle 对照把维护移至读请求完成之后。

```sh
base="$A/target/release/nazo-state-server"
cand="$B/target/release/nazo-state-server"
taskset -c 3 python3 research/full-path-after-139/mget_peer.py "$base" "$cand" "$VALKEY" 2
python3 research/full-path-after-139/batch_delete.py peak "$base" "$cand" "$DISK" --cpu 4
python3 research/full-path-after-139/batch_delete.py rate "$base" "$cand" "$DISK" --cpu 4
python3 research/full-path-after-139/batch_delete.py fault "$base" "$cand" "$DISK" --cpu 4
```

MGET 面板使用 Valkey 9.2.1、单服务核和管线 32，核验每个回复。DEL 的 peak 是新进程 VmHWM，rate 的命中循环包含 MSET 回填。fault 包括确认后 SIGKILL、零字节可写及仅余 7 字节的 WAL 短写，两臂双向重开。固定到达复用 `research/full-path-after-137/offered.py` 的客户端及 window 函数，4 KiB GET/SETEX、16 连接、目标每秒 200,000 次，每窗 131,072 笔，服务和客户端各固定四核。

## Checkpoint 与恢复

在两个临时检出中分别执行以下准备。extent-consumer.patch 只更改原实验消费者。在每种形状上先 seed，将关闭后的同一目录分别复制给两臂的每个窗口，再执行 repeat 或 measure。结果依次为切点数、总耗时、全进程 CPU、窗内 P99，时间单位为 ns。measure 模式沿用历史的重叠写者时间戳，并在该副本上用另一版本 verify。

```sh
git apply "$B/research/full-path-after-139/extent-consumer.patch"
cp research/type-aware-costs/overlap.rs examples/extent_cp.rs
cp research/encoded-path-costs/checkpoint/fault.rs examples/cut.rs
cargo build --locked --release --features persistence --example extent_cp --example cut --example mixed_cp
export CP_ROWS=256 CP_WIDTH=16384
target/release/examples/extent_cp seed permanent "$DISK/seed"
cp -a "$DISK/seed" "$DISK/sample"
taskset -c 6,7 target/release/examples/extent_cp repeat permanent "$DISK/sample" 16
```

其他形状为 8×512 KiB、128×64 B 永久或密集期限。普通 WAL 的混合键宽 Checkpoint 使用 mixed_cp、131,072 行、16 B 值及 sparse/permanent。分道文件故障探针的两臂均使用原有 cut 消费者。先用旧版 `cut seed sync DIR` 生成已关闭的数据，记录 state.wal 的 SHA-256 并复制目录，再注入失败。

```sh
cc -O2 -shared -fPIC "$B/research/full-path-after-139/inode_fault.c" -ldl -o "$DISK/inject.so"
LD_PRELOAD="$DISK/inject.so" INODE_SUFFIX=-0.data "$B/target/release/examples/cut" cut sync "$DISK/copy"
"$A/target/release/examples/cut" verify sync "$DISK/copy"
```

将后缀遍历为 4 组 data/proof、.write、prefix.tmp。EIO 后进程退出 77，旧根摘要相等，旧版可恢复全部值。加入 INODE_KILL=1 时进程在该调用内直接退出 78。首次创建的同组检查使用空目录并对 seed 注入，再用旧版 seed、verify。正常切点另做双向重开。
