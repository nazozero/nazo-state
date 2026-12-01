# #49 最终研究 Checkpoint

生产 `af3f425c13d345e168eddb91dec60ee53baee237`，生产 src 树 `754bfe0a6207a7a16c17e6db1949bd57eb90d27f`。归档分支 `research/49-generic-recovery-boundary` 直接继承 `a44e9bf7e0cc8ba3868e9f1e16c1641f5fa53c5a`，祖先包括 `d73914846806047ec3b40b9b7430d7c15f8ebcb1` 和 `452fce722bee35989c339fbfa8753c9589f42863`。研究收束，生产继续使用原恢复器。

| 归档 | 结果与定位 |
|---|---|
| [证明与采用决定](README.md) · [成熟实现](SOURCES.md) | 字节、写入来源、原生键身份、资源生命周期、事务首错、TTL、损坏与就绪边界。 |
| [同文件异历史](collision.rs) · [CI 实测](evidence/collision.txt) · [原始两帧账本](evidence/ledger.json) | 公开 128 键事务和一次真实 insert 产生与旧候选完全相同的 569 B；原轨迹旧 WAL 成功，候选镜像与两笔真写的镜像均失败。 |
| [泛型生命周期](history.rs) · [12 个完整轨迹](evidence/history.tsv) | 稳定的预期列为实际 open、首读与构造/Drop 路径。panic 用例刻意触发并由测试边界捕获，保持真实错误类别和文件结果。 |
| [键身份](key_identity.rs) · [输出](evidence/key_identity.txt) · [独占资源](resource_order.rs) · [输出](evidence/resource_order.txt) | 同字节、不同合法 schema 得到不同键数；同一 schema 的键代表可观察。逐键零重影的混合基底仍可违反租约交接。 |
| [生命周期成本](COST.md) · [六对逐进程记录](evidence/cost.json) · [独立文件 I/O](evidence/io.json) | 未改生产引擎的两种已有镜像，从强同步写入、维护、重开、校验到最终释放。独立客户端首服沿用 U 的测量。 |
| [Rust 版本](evidence/rustc.txt) · [5 个实测 ELF 身份](evidence/elf.sha256) · [逐文件 SHA-256](SHA256SUMS) | Rust 1.100.0 `0ef1bc386`、Edition 2024、锁定依赖、release。 |

## 实际运行和输入身份

共享本地执行环境在编译期间断开。实际 Rust 结果来自独立的 Linux GitHub Actions runner。研究专用工作流只存在于验证分支；归档分支只增加本研究目录。它在运行前核对生产 src 树、Cargo.toml、Cargo.lock 及父提交局部取像目录的 SHA-256 清单，再从 af3f425 导出源码并构建。未修改原冻结规则。原项目的全库清单检查与这个验证作业分别记录。

- [完整语义与成本验证](https://github.com/nazozero/nazo-state/actions/runs/46659164112/job/142683679602) 使用 `2456efe2ec275041737aff7c8a216d010d72d06f`。CI 成功；原始制品 SHA-256 `e67f12629af1a9926edff1ea1700c53011e2285d1811a3420b74114c0e1effb7`。Git 中保留原始文本收据，不依赖 CI 制品保留期。
- [独立系统调用核算](https://github.com/nazozero/nazo-state/actions/runs/46659591529/job/142685212814) 使用 `6f7295370cff7474701ae8b04cc775c0ca9687a6`。CI 成功；制品 SHA-256 `88eac28a5c027e0087d0558d4164782d8e5cc99a08e9fba49d74d27cd83d72d8`。只额外运行同一个生产成本驱动的 strace，时序不混入六对测量。
- [父提交的故障及并发实物](../49-local-image-publication/CHECKPOINT.md) 继续作为逐分片、封存、普通读进展及连续重开的证据。旧 568 B WAL 的 SHA-256 为 `dbb7ad29a41d1bbf61359de34a62c4becd114860e09d6f5a3d667e258472296e`；新 569 B WAL 为 `a5861c6b686cc338471ab624456c033937c39400412d18fcba92f0a0c1bdef00`。

## 复现

在包含本提交及生产 pin 的仓库上，使用 Rust 1.100.0、Edition 2024、Linux x86_64、Python 3.11+、Git、strace。输出必须是尚不存在的绝对目录。已预取 Cargo.lock 依赖时可设置 `CARGO_NET_OFFLINE=true`。脚本不改变仓库。定时或内存环境不同、哈希表枚举顺序不同可导致计时、ELF 或新生成的性能镜像散列变化。569 B 来源碰撞必须逐字节相同。

```sh
cd research/49-generic-recovery-boundary
sha256sum -c SHA256SUMS
out=/absolute/path/to/new-nazo49-run
sh reproduce.sh "$out"
python3 image_ledger.py ../49-local-image-publication/serde/images
python3 audit_io.py "$out/target/release/examples/recovery_cost" "$out/io-run" > "$out/io.json"
```

`evidence/elf.sha256` 给出了真实 CI 工作区的绝对路径，用于识别被测程序；重建的 ELF 可按文件名对照。附带的 `SHA256SUMS` 用于核验本研究目录内的交付物。
