# 20801 · 独立持久故障路径修复

可单独 cherry-pick 的代码提交 [4ed294ef](https://github.com/nazozero/nazo-state/commit/4ed294efbf535da721e2e5f7d038c04b1f92aa15) 从 ce961375 分出，分支清单提交为 [a0d52b65](https://github.com/nazozero/nazo-state/commit/a0d52b658d701290f79d0a3736bb47486ca28589)。Journal、Committer、原操作枚举、默认 TTL 编码和 open_at 恢复实现与 ce961375 的对应代码逐字节一致。没有新增 API 或 WAL 操作。该候选和服务端空行兼容补丁可以分开评审。

| 观察 | 冻结基线 | 独立候选 |
|---|---:|---:|
| Hash 门控在真实持久错误确认后放开，update / transaction 用户回调次数 | 1 / 1 | 0 / 0 |
| 相同 read / read_many 对照 | 0 / 0 | 0 / 0 |
| 真实文件锁，普通双 Put 续期后重开 | InvalidData | InvalidData |
| 完整 checkpoint 后双向读取同一 OS 锁镜像 | 成功 | 成功 |
| 2500 万次普通读，六对吞吐 / CPU 相对基线 | 1 / 1 | 0.998 / 1.002 |
| 2500 万次普通覆盖，吞吐 / CPU | 1 / 1 | 1.003 / 0.997 |
| 500 万次双键事务，吞吐 / CPU | 1 / 1 | 1.003 / 0.997 |

已获准的回调可以继续执行；进入持久化序列化前再次检查健康。工作区对实际不可写文件的错误、WAL 字节、重开结果、锁外析构及 panic 分别断言。旧格式的两种相反资源生命周期仍有 #78 记录的限制。V / S 的外部真实探针与固定负载、普通 CPU 计数、逐轮和真实 ELF 在此目录。CPU 使用单线程进程时钟，不含同步睡眠，六对长窗只验证对应 Memory 负载。

在含相关固定提交的 Linux 工作副本，用 Python 3.12+ 和 Rust 1.100.0 执行：

```sh
python3 research/cli-pipe/admission/admission.py . /tmp/new-c79-admission
git worktree add --detach /tmp/c79-source 4ed294ef
cargo +1.100.0 test --manifest-path /tmp/c79-source/Cargo.toml --workspace --release --all-features --locked
```

[回调、原 WAL、交叉打开、原生键及租约](checks.json) · [全部成本配对](cost.json) · [实际 ELF](elf.txt)
