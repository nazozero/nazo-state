# ext4 Sync · 静态双键事务与动态双键替换／删除

这组成本在固定生产源码 `c0e4b1f21f1eb214c9b0a956e886fdca0f468d61` 的同一发行 ELF 内比较两种 API。单线程绑定 guest CPU 6、16 分片、原生 u64 键值。每个进程从同一已 checkpoint 的种子目录开始。计时中操作 2,048 对不同且已存在的键，静态和动态都返回相同结果。每个进程在计时后对全部 4,096 个键进行即时及同版本重开校验；同一工作负载的 12 份 WAL 均为相同字节，共 2,049 个有效帧。逐个检查了长度、长度补码及 CRC。原始纳秒、各臂 CPU 与分配调用保存在 raw.tar.xz。

六个邻接配对在静态先与动态先之间交替。吞吐是固定工作量除以实际 wall，CPU 使用进程 CPU 时钟。此小型 Sync 面板在同一观察方式中同时计数分配和逐笔计时。RSS/PSS 是结束时对嵌入进程的 smaps_rollup 读数。报告每臂 nearest-rank P95/P99，每臂 2,048 个样本。物理主机独占及底层缓存未知。同步调用计数使用单独的 32 次工作量；4/4 个操作/API 单元分别实测 32 个成功 WAL fdatasync 和 32 个确认。

| 动态／同义静态 | 吞吐 | CPU/op | 分配/次，静态→动态 | RSS | PSS | P95 | P99 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 两键替换 | 1.0861 | 0.7992 | 4 → 8 | 1.0025 | 1.0062 | 0.8786 | 0.7090 |
| 两键删除 | 0.9816 | 0.9800 | 5 → 7 | 1.0000 | 1.0021 | 0.9693 | 1.1804 |

动态删除 P99 六对为 0.664、1.012、0.432、1.689、1.350、1.349。替换的 realloc 从静态到动态均为 1 次/操作，删除均为 0。所有绝对量、方向和单轮范围可从 [summary.json](summary.json) 及 [rows.jsonl](rows.jsonl) 复核。

## 复算与重跑

在本目录运行，使用新建的运行目录、可写的 ext4 以及包含固定提交的仓库。运行驱动要求 guest CPU 6 可用；其他主机可显式传入可用 CPU。

~~~sh
set -eu
work=$(mktemp -d)
tar -xf raw.tar.xz -C "$work"
python3 verify.py "$work/out"

source_sha=c0e4b1f21f1eb214c9b0a956e886fdca0f468d61
mkdir "$work/source"
git -C "$NAZO_REPO" archive "$source_sha" Cargo.toml Cargo.lock README.md rust-toolchain.toml src crates | tar -xf - -C "$work/source"
mkdir -p "$work/source/examples"
cp sync_cost.rs "$work/source/examples/"
CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$work/target" cargo +1.100.0 build --manifest-path "$work/source/Cargo.toml" --release --locked --features persistence --example sync_cost -j1
binary="$work/target/release/examples/sync_cost"
python3 run.py "$binary" "$source_sha" "$work/new-out" "$EXT4_DATA_ROOT" --cpu 6
python3 verify.py "$work/new-out"
python3 transitions.py "$binary" "$EXT4_DATA_ROOT" "$work/new-counts.json"
~~~

首个构建在编译第三方 syn 时收到 SIGKILL，未启动计时。随后用相同锁定依赖的已编译产物及单编译任务构建成功。实际 ELF SHA-256 为 `76b244909d48321e8b0ffbe760f7083ec051dc87062e614ae74510eabbe7fadc`。[运行前计划](plan.json) · [独立同步计数](transitions.json)
