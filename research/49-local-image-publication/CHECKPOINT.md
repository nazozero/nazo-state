# #49 Checkpoint · 局部取像和泛型恢复

生产基线 `af3f425c13d345e168eddb91dec60ee53baee237`，研究父提交 `d73914846806047ec3b40b9b7430d7c15f8ebcb1`，再上代 `452fce722bee35989c339fbfa8753c9589f42863`。本目录保存原补丁、修正版、被测源码身份、真实文件镜像和原始时间戳。采用决定与阻断项见[完整报告](README.md)。

| 项目 | 可核验的交付 |
| --- | --- |
| 未加极远 TTL 检查的实验版 | [unguarded.patch](unguarded.patch)，SHA-256 `a7e0105cfaf8f6a425c7418b25516bcf201d45931a96b6a2170ef8a3dfbb3dac` |
| 加入 TTL 保护的最终研究版 | [local-checkpoint.patch](local-checkpoint.patch)，SHA-256 `b08843f3470dbf428460102512fe123073e286e476f7836c9f6586bf0733e1a4`。仍有独立的通用 Serde 反例 |
| 主性能与故障探针的准确输入 | 研究版再应用 [measured-format.patch](measured-format.patch)。二者只差一个函数签名的换行；为精确复现，保留全部源文件、锁文件、依赖及 ELF 散列。[三臂构建收据](evidence/build) |
| 工具链与单测 | Rust 1.100.0 `0ef1bc386`、Edition 2024。[修正版 83 项通过、0 失败、5 个忽略的入口](evidence/tests/cargo.txt) · [Clippy](evidence/tests/clippy.txt) |
| 实际错误镜像 | [泛型单次写入的两个 WAL](serde/images) · [极远 TTL 的四个 WAL](range/images) · [时间边界](proof) |
| 成本 | [主面板](evidence/performance.csv) · [全部原始请求](evidence/trace-index.json) · [额外无维护/长 TTL 单元](extra/README.md) · [独立系统调用与内存核算](evidence/account.log.gz) |
| 发布与恢复 | [56 次连续发布故障收据](evidence/cuts.csv) · [中断 open 与 CRC 拒绝](evidence/reopen.csv) · [最终同步的读写进展](sync-gate/README.md) |
| 源码、数据完整性 | [成熟实现源码对照](SOURCES.md) · [逐文件 SHA-256](SHA256SUMS) |

## 核验原件

在本目录执行。验证器会逐笔恢复主面板的三个原始 u64 时间戳，核对每个队列与 API 分位、实际维护窗口和截止完成数；附加面板与先行组各自核对压缩及展开后的散列和端到端分位。物理收据按每个事务 ACK 判断，另验极远期限的四份文件以及新模型结果。旧 208,952 组来自父提交。

```sh
PYTHONDONTWRITEBYTECODE=1 python3 verify.py
```

## 复现

需要含 af3f425 的 Git 仓库、Rust 1.100.0、锁定依赖、Linux、C 编译器与 Python 3。work 使用有写权限的普通文件系统空目录，out 使用新目录。以下用与实测相同的六个 guest CPU 作为例子。先在当前研究 checkout 的本目录设置参数。

```sh
here=$(pwd)
repo=$(git rev-parse --show-toplevel)
previous="$here/../49-resident-checkpoint"
out=/tmp/nazo49-local-rebuild
work=/path/on/ordinary-filesystem/nazo49-work
mkdir -p "$work" "$out/receipts"
export RUSTUP_TOOLCHAIN=1.100.0
sh build.sh "$repo" "$previous" "$out/source"
python3 physical/run.py "$out/source/bin/cut" "$work" "$out/receipts/cuts.csv"
python3 physical/reopen.py "$out/source/bin/cut" "$work" "$out/receipts/reopen.csv"
python3 perf/account.py "$out/source/bin" "$work" "$previous" "$out/receipts"
taskset -c 0-5 python3 perf/run.py "$out/source/bin" "$work" "$out/receipts" --reps 6
python3 perf/summarize.py "$out/receipts"
python3 perf/pack.py "$out/receipts"
sh range/run.sh "$repo" "$here/unguarded.patch" "$here/local-checkpoint.patch" "$out/range"
sh serde/run_serde.sh "$repo" "$here/local-checkpoint.patch" "$out/serde"
```

实际主面板和物理驱动通过 `perf/build-direct.py` 使用相同的锁定 release rlib，逐臂直接链接；三臂的全部 rustc 参数与 SHA 在 `evidence/build/`。要复现这一构建方式，可将 Cargo 1.100.0 构建的生产 `target/release/build`、上述 source 三臂根目录和一个空输出目录传给脚本。Cargo 的等价构建与直接链接可能得到不同 ELF，测量时须记录实际身份。时钟干预仅链接在其专用 fixture，正式性能二进制未加入时钟、系统调用或 fallback 计数探针。采集的 ext4 为 guest 挂载报告，statfs 通用 Linux ext 文件系统标签显示 ext2/ext3。构建期间共享 guest 存在资源竞争，正式进程逐个运行并记录负载。

```sh
python3 perf/build-direct.py "$out/source/production/target/release/build" "$out/source" "$out/direct" production encoder local
python3 extra/link.py "$here/perf/workload.rs" "$out/direct" "$out/extra-bin"
taskset -c 0-5 python3 extra/run.py "$out/extra-bin" "$work" "$out/extra"
python3 extra/summarize.py "$out/extra"
```

泛型 fixture 预期观察到一次新文件的 InvalidData。该断言通过即表示已复现当前候选的缺陷。O(活数据) 的驻留基底、自然合批、文件及目录两道同步、自定义编解码和未通过的晋级条件都保留在判断范围内。公开 open 的时间与独立客户端第一次正确响应由不同实验测量，后者沿用 U 的结论。[U 的首服验收与恢复](https://github.com/nazozero/nazo-state/issues/51#issuecomment-7309053885)
