# 同文件自然合批与跨文件独立确认

使用真实 Store 公开字节接口和 Linux tmpfs。无门控的测量中，一个调用者顺序提交 128 次，四个和十六个调用者各自顺序提交 128 次，各调用者使用独立且固定的 8 B 键，每次写 32 B 值。各组共享一个 lane。每个进程内的组仅在各自开始时用一个 barrier 对齐；请求之间无休眠或强制等待，四次重复各建新库。计数区间为启动后、关库前的前台提交。每组结束重开，核对每个最终值。

| 调用者 | 四轮总提交 | 四轮总文件同步 | 平均每次同步覆盖的提交 |
| ---: | ---: | ---: | ---: |
| 1 | 512 | 512 | 1.000 |
| 4 | 2,048 | 1,738 | 1.178 |
| 16 | 8,192 | 6,787 | 1.207 |

前台应用写入均为 64 B/提交。这里计算的是应用调用成功后记账的文件同步，含同一文件不同分片间的自然重叠。原型的内存分片键控哈希、操作系统调度和 tmpfs 都会影响实际组大小。[逐组收据](evidence/concurrency.txt)

受控用例在同一真实提交路径用 LD_PRELOAD 暂停前两次 lane-0 的 fdatasync，开放后每次都实际调用原系统调用。第一笔 ID 0 已进入门控时，lane-1 一笔先获得 ACK；之后新到达的 lane-0 调用者在该文件上追加。第一次放行前已见 7 帧；第二次 fdatasync 等待放行时，ID 0 已返回，而 follower 返回计数为零。这验证了第一笔同步捕获的票号边界。全部完成后，lane-0 的 11 笔提交在 interposer 出口前共调用 4 次 fdatasync，两条 lane 总计 12 次，重开恢复 19 项。门控为正确性调度控制，无设备延迟或吞吐推论。实际独立 ACK 发生在不同的内存分片；共享键或分片的操作仍可等待。固定随机路由与线程调度均未作假设；超时会使检查失败。

## 复现

在研究目录运行，使用 Rust 1.100.0、C 编译器和空闲 tmpfs。门控共享库需放在允许可执行映射的位置，数据库和标志均建在本次专用目录内。

```sh
set -eu
cargo build --locked --offline --release --bin concurrency
cargo test --locked --offline --release --lib native::
work=$(mktemp -d /dev/shm/fold49-concurrency.XXXXXXXX)
build=$(mktemp -d)
trap 'rm -rf "$work" "$build"' EXIT
mkdir "$work/gate"
cc -std=c11 -fPIC -shared -O2 -Wall -Wextra -Werror sync_gate.c -o "$build/gate.so"
target/release/concurrency natural "$work/natural"
FOLD_GATE="$work/gate" LD_PRELOAD="$build/gate.so" target/release/concurrency controlled "$work/controlled"
```
