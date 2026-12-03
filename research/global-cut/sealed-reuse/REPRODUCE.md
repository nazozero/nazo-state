# 复现控制

取 `nazozero/nazo-state` 的提交 `580dcb8f8f8501691c8f93a19f308598486e5686`，在 Linux、Rust 1.100.0、Python 3.11+ 下运行。`f3` 指向该仓库的 `research/global-cut`。`source_fs` 是 ext4 的可写临时目录，`other_fs` 可指向 `/dev/shm`，二者须为不同 st_dev。控制自动建立并清理私有子目录。真实 ENOSPC 控制要求内核允许用户和挂载命名空间，使用单独的 1 MiB tmpfs。源码来自固定仓库，本包仅包含新增控制和收据。

```sh
target=$(mktemp -d)
CARGO_TARGET_DIR="$target" cargo build --release --locked --examples --manifest-path "$f3/Cargo.toml"
driver="$target/release/examples/checkpoint_fault_driver"
python3 faults/controls.py "$f3" "$driver"
python3 source-swap/preseal_control.py "$driver"
python3 portable/archive_control.py "$driver" --source "$source_fs" --target "$other_fs"
python3 bounds/sparse_bounds.py "$f3"
```

`faults/receipts.jsonl` 包含 24 项事件记录，首行是原 F3 异库替换控制。`source-swap/preseal.json` 是另一个先打开引擎、再替换两片合法 WAL 的对照。两份 ELF 摘要分别对应同一固定源码的两个本地构建。`portable/receipt.json` 记录每个目标的新增对象、引用、验证读及独立恢复。`bounds/sparse_bounds.json` 是固定轨迹的逻辑内容写量推导，不计为候选运行实测。独立复跑时设备号、inode 余量和 ELF 摘要可能因挂载、构建路径或编译产物而异。
