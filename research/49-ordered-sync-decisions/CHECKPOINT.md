# #49 · 有序依赖同步研究 Checkpoint

父提交 `583b0d227f1afd704e3007b7d4437b9366da99a4`，来源根树 `411c52a77b438edd6d4f3dc6101877846e128e18`。生产为 `af3f425c13d345e168eddb91dec60ee53baee237`，原 `src` 树 `754bfe0a6207a7a16c17e6db1949bd57eb90d27f`。服务证据为 `b795f19540ffd3b8f2b5b62af99793dac96f3e3c`，研究分支 `research/49-ordered-sync-decisions`。

[证明和采用决定](README.md) · [固定源码与故障回归](SOURCES.md) · [给 C 的首份反例](https://github.com/nazozero/nazo-state/issues/75#issuecomment-7313768275)

## 复现

从本提交的仓库根目录运行，要求带 rustup 的 Rust 1.100.0；仅使用标准库。若只有独立安装的同版本编译器，删去选择器 `+1.100.0` 并确认 rustc -Vv。两个独立可执行文件仅运行有限逻辑模型。无需专用存储、网络或服务进程。

```sh
cd research/49-ordered-sync-decisions
sha256sum -c SHA256SUMS
out=$(mktemp -d)
rustc +1.100.0 -Vv
rustc +1.100.0 --edition=2024 -D warnings shared_sync.rs -o "$out/shared_sync"
rustc +1.100.0 --edition=2024 -D warnings partitions.rs -o "$out/partitions"
"$out/shared_sync" > "$out/shared_sync.txt"
"$out/partitions" > "$out/partitions.txt"
diff -u shared_sync.txt "$out/shared_sync.txt"
diff -u partitions.txt "$out/partitions.txt"
```

## 可复核结果

- [shared_sync.rs](shared_sync.rs) / [实际输出](shared_sync.txt)。两种初态、两键、三种原子操作，长度 1–4 的全部操作串及连续分组。共 1,554 种组合、3,732 个组，74,406 次崩溃切点/镜像检查及 43,996 次公共观察检查。19,492 次不确定确认检查包含在切点检查中，同一镜像可能被多次检查。模型对已准入窗口使用全序原记录、合法完整前缀及截断末帧；它的正例不含旧 C 的首错后缀承诺。五项反向变体均被拒绝：后继从公共旧值计算、提前发布、提前 ACK、应用半帧、暴露事务的半次更新。
- 同一程序的定向断言另查严格同连接合同、不同会话已独立准入、时钟跨过 deadline、等待前驱 ACK 才提供新输入、FIN / 硬断连 / 普通错误、本进程真实 Rust unwind。同步/网络/重开是抽象事件，未注入服务 panic、未实际测量设备。TTL 模型使用离散时钟；带 PERSIST 的耐久后像差异由报告中的两步构造给出。
- [partitions.rs](partitions.rs) / [实际输出](partitions.txt)。对 1–8 次同连接无 TTL INCR 的所有连续分组，在每一组分别注入可能的故障，前面的组均已确认。总计 255 种分组，原 C 失败规则各长度仅全单笔通过（共 8 种）。显式将组内全部操作均定义为已尝试、容许有效未确认前缀的替代规格，255 种均通过此项恢复检查；它不是当前 C 合同，且此程序只检查分组与恢复上界。
- 工具链见 [rustc.txt](rustc.txt)。运行两个模型并逐字节比较了仓库收据。所有计数都是模型检查次数，没有扩大原工程测试范围。研究目录外的生产源、格式、服务和工作流由父树继承。常规冻结快照任务与本模型是不同的验收。
