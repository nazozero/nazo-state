# E 的字节值编码与 V2 见证 WAL

本轮只组合 E 在 df5065c3 固定的字节值适配器和 f950cc7 的 V2 见证四 WAL。公开 Nazo API 在单 WAL 和 V2 分别运行 Vec 与 Bulk。Rust 1.100.0、Edition 2024、原发行构建采用 ThinLTO 和一个 codegen unit。相同 ELF 也包含官方 Kevy Embedded 7.0.0 `core,persist` 与 Always 对照。取值类型只在独立进程的入口选一次。Bulk 使用 E 的 `serialize_bytes` 和 `deserialize_bytes` 实现，保存真实拥有的 Vec。公开调用、键和对象大小、线程、工作量均相同。Kevy 的成功路径和正常重开参与对照，写入后锁内可见状态与故障合同与 Nazo 分列。[预注册](PLAN.md) · [七项指标](TABLES.md)

4×4 KiB 覆盖中，V2 Bulk 相对 V2 Vec 的配对中位为 1.021 倍吞吐、0.866 倍 CPU/op 和 1.076 倍写 P99。相对官方 Kevy，V2 Vec 为 0.919 倍吞吐、1.227 倍 CPU/op，Bulk 为 0.992 倍吞吐、1.086 倍 CPU/op。Bulk 的写 P99 为 Kevy 的 0.862 倍，三轮均较低。恢复是最稳定的收益，前台结果不足以把组合定为普遍加速。

4×64 B 80/20 中，V2 Bulk/Vec 为 0.876 倍吞吐和 1.090 倍 CPU/op，两项三轮全不利。4×4 KiB 80/20 为 1.002 倍吞吐、1.035 倍 CPU/op，CPU 三轮全不利。对 Kevy 的两个混合比分别为 0.801/1.012 和 1.003/1.232。

单调用者 64 B 覆盖中，V2 Bulk/Vec 为 0.967 倍吞吐、1.115 倍 CPU/op，两项各有两轮不利。单 WAL 的 Bulk 亦为 0.982 倍吞吐、1.067 倍 CPU/op。保留小对象反例。

Postcard 1.2.0 的 `serialize_bytes` 写长度后一次提交 slice。恢复用 `deserialize_bytes` 取得长度对应的连续借用，再由 E 的 visitor 创建拥有型 Vec。借用范围内的地址、原生类型以及既有 WAL/同步流程均沿用原路径。大对象节省了处理长字节序列的开销，前台配对还包含请求类型单态化和正常 I/O 波动。

## 实际保存格式及恢复

在单 WAL 与 V2 各从一个完整已关闭的种子库创建两个副本，追加相同序列。覆盖从 0 至 16,384 字节的八种值、空值、含 NUL 数据和多键删除。V2 中 A 在 lane 0，B 读取 A 并 Keep，随后持久化到 lane 1。真实帧尾解析得到 A 序号 11，B 序号 12，B 的见证向量为 [11,2,2,2]。外层长度和 CRC 验证通过。单 WAL 的实际文件以及 V2 的五个实际文件均逐字节一致。两种声明类型都成功打开对方历史、checkpoint、写入后缀，原写入类型再次完整重开。形式上复用已发布的强同步格式，这批证明没有引入新的码流或器件故障假设。[字节和交叉读取收据](proof-receipt.json)

另从同一真实 V2 映像打开六对新进程，每进程读取保存的 1024 条 4 KiB 记录，四条数据 WAL 均有实际内容。每次打开后验证全部 128 个键及全部文件 SHA、长度未改。Bulk/Vec 的开库 CPU 为 0.399 倍 [0.325,0.446]，开库墙钟为 0.684 倍 [0.450,0.810]，两项六轮均更低。CPU 区间仅涵盖公开 open，排除之后的全值 oracle。该测量读热页缓存，没有声称物理冷盘速率。[同映像恢复及实际文件摘要](recovery-receipt.json)

## 环境及复跑

本轮仅使用 WSL2 Docker 的 CPU 10、12、14、16、18。四线程固定在前四个允许 CPU，128 键、256 分片、真实 fsync overlay 文件。WSL 主机后端和 SMT 的独占性未核验。原 512 键范围的四个进程先用于耗时校准，纯写单进程约 12 秒。正式短范围按预先调整后的计划测量并保存全量，不与 RTE 的 V2 正式门合并。[最初计划](PLAN-initial.md) · [校准收据](calibration.jsonl) · [正式逐轮](rounds.jsonl) · [环境](environment.txt) · [ELF 与源码](summary.json) · [引擎原件核验](source-validation.json)

研究脚本置于 `/eng/byte-witness-combo`。从包含下面两提交的 Git 工作区提取所需文件。这里的 `git archive` 应在宿主执行，再将小型源码归档和脚本放入隔离容器。基准使用 crates.io 的正式锁定包和缓存。

```bash
git archive --format=tar --output=base.tar f950cc7cb8c67a755685dc4a8224ab98a52afd95 src crates tests Cargo.toml Cargo.lock rust-toolchain.toml README.md research/parallel-batched
git show df5065c3cd282325ce9e668874f7d1ce2fae7d2b:research/87-durable-encoding/engine/probe.rs > e-original.rs
```

```bash
cd /eng/byte-witness-combo
mkdir source
tar -xf base.tar -C source
python3 -c 'from pathlib import Path; import tarfile; p=tarfile.open("base.tar"); Path("source-commit.txt").write_text(p.pax_headers["comment"] + "\n")'
date -u +%Y-%m-%dT%H:%M:%SZ > prepared-at.txt
python3 prepare.py source e-original.rs
bench=source/research/parallel-batched
taskset -c 10,12,14,16,18 cargo +1.100.0 build -j 5 --locked --offline --release --features parallel --manifest-path "$bench/Cargo.toml" --bin parallel-batched-bench --target-dir "$PWD/build"
python3 run.py
cp codec-proof.rs recovery-proof.rs "$bench/src/bin/"
taskset -c 10,12,14,16,18 cargo +1.100.0 build -j 5 --locked --offline --release --features parallel --manifest-path "$bench/Cargo.toml" --bin codec-proof --bin recovery-proof --target-dir "$PWD/build"
taskset -c 10,12,14,16,18 python3 proof.py build/release/codec-proof proof-final
taskset -c 10,12,14,16,18 python3 recovery.py build/release/recovery-proof recovery-evidence
```

