# 封存引用的故障控制

这里的 Python 驱动在单一写者管理的可信目录中，把 F3 已经写好、关闭并同步的文件硬链接到恢复点。它保留 F3 的 48 字节双分片 epoch.root。整个目录生成和重开使用原版 F3 的 Rust 驱动，读回检查两个分片共八个字段，包括预期不存在的键。

此控制预先对封存输入建立 SHA-256 并在新增链接上重读校验。因此它演示的是已知身份如何被验证，不能作为免扫描、仅按增量耗时的性能证据。两个根共用同一 inode 时，原地损坏可能同时破坏两者。所有测试均为运行中的 Linux 文件系统和进程故障，不模拟设备掉电。

## 复跑

从固定提交 `580dcb8f8f8501691c8f93a19f308598486e5686` 取研究目录。在 Rust 1.100.0、Python 3.11 及 Linux 上运行，环境须允许用户命名空间挂载私有 tmpfs，工作目录和 /dev/shm 应分属两个文件系统。

```sh
f3=/path/to/nazo-state/research/global-cut
target=$(mktemp -d)
CARGO_TARGET_DIR="$target" cargo build --release --locked --examples --manifest-path "$f3/Cargo.toml"
python3 controls.py "$f3" "$target/release/examples/checkpoint_fault_driver"
```

`receipts.jsonl` 保存每项观测，含构建后的驱动和研究脚本摘要。`kernel-ENOSPC` 使用私有 1 MiB、160 inode 的 tmpfs，实际耗尽数据块或 inode 后由内核返回 errno 28，恢复过程读仍满的源卷并写入另一目录。`injected-ENOSPC` 在换根或回收后的控制钩子返回错误，用来验证错误结果的歧义。进程中止测试由父进程在子进程到达指定位置后发送 SIGKILL。跨文件系统的独立副本控制验证移除源文件后仍可恢复，该接收端位于 tmpfs。

`local-link-accounting` 只核算源文件已封存且已同步之后的发布。两个分片共六个源文件 16,936 B，新增 payload 写 0 B，正式选择器和首次建库空选择器各 48 B。源库与恢复点路径按设备号和 inode 去重后，新增普通文件的实配量为 4,096 B。目录项、文件系统日志、源文件写出和重读校验另外计量。
