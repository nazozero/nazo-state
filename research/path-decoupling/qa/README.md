# 最终运行时验证

正式运行时提交为 `8af9ad3a1dc17c16c6150b4a0e77e96fcff06d1c`，各进程 JSON 中记录服务 ELF 校验值。每类模式从新目录与独立服务进程启动。固定种子模型在每轮 1,088 条操作之后检查 1,024 个键的值与期限类别。另外设置 5 ms 期限探针，下一轮验证其自然过期；Write、Sync 每八轮执行一次显式屏障和检查点。每模式约 180 秒。最后直接杀掉服务，从相同目录重新启动 Write、Sync 并逐键校验。内存模式遵循易失合同。[原驱动](../../encoded-engine/continuation/evidence/adoption/longrun/continuous.py) · [三模式的逐轮数据和结尾校验](stability)

以下命令在仓库根运行。原设备为 ext4，分别将 Memory 绑 CPU 7,8，Write 绑 CPU 7，Sync 绑 CPU 8。各模式目录由驱动创建和回收。稳定性数据用于检查状态及资源变化，与单独的性能计时分开解释。

```sh
python3 research/encoded-engine/continuation/evidence/adoption/longrun/continuous.py "$PWD" SERVER EXT4 OUT memory --seconds 180 --period .15
python3 research/encoded-engine/continuation/evidence/adoption/longrun/continuous.py "$PWD" SERVER EXT4 OUT write --seconds 180 --period .15
python3 research/encoded-engine/continuation/evidence/adoption/longrun/continuous.py "$PWD" SERVER EXT4 OUT sync --seconds 180 --period .15
cargo test --locked --workspace --all-features
cargo test --locked --release --workspace --all-features
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
```

本机测试与格式检查使用 Rust 1.100.0 和锁定依赖。每个 profile 通过 205 个顶层测试，另有 9 个标为忽略的用例。测试套件另外调用的子进程打印其自身的结果，同一验证不重复计入总数。[Debug](debug.log) · [Release](release.log) · [Clippy](clippy.log)
