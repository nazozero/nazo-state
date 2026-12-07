# #140 后的大对象生命周期与 Checkpoint

基线为 1feb2764。采用结果、同机竞品、不利对照及故障窗口计数见对应 PR。Linux x86-64，AMD EPYC 9V74，Rust 1.100.0，仓库 release 配置，持久化目录为 ext4。A、B 分别为基线、候选的独立临时检出。

从候选仓库运行下列命令。BASE 和 CAND 指向各自用 cargo build --release --locked -p nazo-state-server 编译的绝对路径，VALKEY 指向 Valkey 9.2.1，DISK 为测试文件系统上的空临时目录。

```sh
P=research/full-path-after-140
taskset -c 3 python3 "$P/tcp_lifecycle.py" "$BASE" "$CAND" "$VALKEY" 2
taskset -c 3 python3 "$P/tcp_lifecycle.py" "$BASE" "$CAND" "$BASE" 2 --replica
```

删除吞吐包括回填、收齐确认、删除和消费全部回复。删除 P99 为八条流水的返回时间。撤回的 TCP 空闲回收见 a3a7c01d 及其中的 idle_tcp.py。消融时仅将该版的服务端 main.rs、reactor.rs 还原至 #140，三臂轮换比较 512 KiB 值的 SET + DEL，每窗 256 批。

在两个临时检出的 examples 目录中复制 retained.rs、unlock.rs、cp_gate.rs，在各自根目录运行以下命令。retained 的输出依次包含样本形状、测量段墙钟和线程 CPU、P99、返回值总容量、PSS 增量 KiB，以及最终释放这些返回值的墙钟和线程 CPU，时间单位均为 ns。

```sh
cargo build --release --locked --features persistence --example retained --example unlock --example cp_gate
taskset -c 2 target/release/examples/retained 1024 131071 1 take
taskset -c 2 target/release/examples/retained 1024 131071 1 seeded
target/release/examples/unlock 8
target/release/examples/unlock 32
```

将 take 换成 conditional、exchange、drop 或 cycle 可测校验取走、交换、立即丢弃和重插。基线和候选按 AB/BA 交替。unlock 只暂停目标分配的释放，验证同分片读能否在释放结束前完成。向 checkpoint_fault.py 依次传入 A、B 的 cp_gate 绝对路径和 DISK 即可复验旧代删除及目录同步期间的事务、第二个切点和重开。

Checkpoint 的性能消费者复用 ../full-path-after-139/README.md 中的 extent_cp。先 seed permanent，将同一已关闭目录复制给各测量窗，再 measure permanent，用另一臂 verify permanent。CP_ROWS、CP_WIDTH 分别取 128/64、256/16384、1024/65536，两个 CPU，每组 12 轮交替。百万键和逐笔 Sync 分别复用 #140 的 pair_million 与 research/encoded-engine/persistence/embedded.rs。Sync 用 op、sync、owned，两个 CPU，四个调用者各确认 256 笔 16 KiB 写入。

持久化 MSET 借入输入候选已撤回。独立复核可用提交 e1bbeed4 中的 batch_put.py 及相应服务。八个输入位置均为 512 KiB，每笔变值。嵌入式对照在该候选的同一个二进制里，交替调用 replace_many_borrowed 或复制全部输入再调用 replace_many_owned。两种方法在同一个 ext4 WAL 上按 ABBA/BAAB 交错，按每臂每窗 192 笔计算 P99，重复六轮，含重开校验。
