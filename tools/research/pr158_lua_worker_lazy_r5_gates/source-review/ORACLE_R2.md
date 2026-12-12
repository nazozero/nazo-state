# Lazy R5 共同 oracle 的 Rust 2024 生命周期修订

## 实际首轮结果

Run `48972266146`、helper `3b58ccf63fcbe5f5e18f3b2489f77d0e0c972c97` 的 parent 在 full-default libtest 编译阶段退出 `101`。此前 manifest/rustc-version/cargo-version/rustfmt 四阶段均退出 0；五个进程组均已回收且 quiescent，没有 timeout、signal 或未结束的子进程。实际 libtest ELF 0、测试执行 0、candidate 执行 0。这个结果不是计划中的 parent 冷资源断言反证。

原始 ZIP 保留在相邻 `lua-worker-lazy-r5-gate-kit/actual-r1/`：

| Artifact | ZIP 字节 | SHA256 |
|---|---:|---|
| 16616365652，raw parent | 148834 | eea7eb07873bd215d597bb0e41565c93c4f363abb701baef88b806f0d9a5a95e |
| 16616142165，summary parent | 11733 | 1fdb3ac4a89b41b94a1b31ff684b54e384b6c5335ef3b03e0542c2c87ce1b829 |

压缩 tar SHA 为 `d9cfb3ac3a0a0efb3f1b09873496346bb6229ac91dded65b5ee5428b42589f29`。11 个原始成员逐体匹配 archive receipt；两处 summary 正文一致。实际前后源身份一致，6 个 parent 源正文与本地实际 Git 对象匹配；18 个 helper 文件与已冻结 payload 匹配。完整 stderr 保存在原 ZIP/tar 内，诊断片段另存 `compiler-errors.stderr`。`json-render-diagnostics` 将错误显示到 stderr，所以 stdout 中 compiler-message error 行数为 0 不代表编译成功。

## 精确失败点与最小修订

共同 `script/work_lifecycle_tests.rs:246` 报 E0597 / E0505：

```rust
(Arc::new(bind(address, &probe).unwrap()), probe)
```

私有 fixture 的返回类型是 `io::Result<impl Runtime<Source>>`。Rust 2024 默认 opaque capture 包含参数中的借用生命周期，调用方把结果放进要求拥有生命周期的 runtime Arc 时，编译器认为它仍借用局部 `probe`。函数正文仅将 `probe.clone()` 存入 owned Source 和临时 observation guard，真正返回的对象没有借用 `probe`。parent 返回 owned tuple，candidate 返回 owned Bound。

修订只把这个 **cfg(test) 私有函数** 的返回类型改为 `io::Result<impl Runtime<Source> + use<>>`。这也是实际 Rust 1.100 编译诊断给出的 precise-capture 修复。`rustfmt` 同时将长签名分为四行并增加末参数逗号；将这一完整签名恢复后，文件与旧 oracle 逐字一致。没有改变生产实现、断言、清理顺序、观察计数、超时或脚本负载。

两臂使用同一 33640 字节的修订 oracle：SHA256 `8f514f9e4a0270d2598cc342453754960321ec569f74fe59bd1dd1667a3cc91e`，Git blob `d8bd09827b090d8c0c91fde243bd338975b38fed`。冷资源目标断言从 664:5 顺延为 **667:5**；断言类型、消息、左右 tuple 未变。Source prelude 的 227:21 panic 位于签名之前，行号不变；旧 work.rs/work_tests.rs 完全未改。

## 源冻结与后续门

两叶仍以 `c7218b734c300c207c6f69959338aad2eb4e9fb3` 为唯一 parent。相对于原已发布 source leaf，各自仅共同 oracle 和完整 source manifest 两路径改变；原生产 patch 和 candidate-over-common patch 逐字继承。2732 条 manifest 保持完整。

| 角色 | 原提交 | 新 planned tree |
|---|---|---|
| common | cfe006cabd104ba51dcd7563837f959dfced21b1 | 13bd3d38919b2d79c054f7206408d6f0e18f0355 |
| candidate | ae5e451ffca912e138269290537a148afa9fc3cb | b06c8ee3aeb907359870dbe7a1135fba984066a1 |

`root-freeze-common.json` / `root-freeze-candidate.json` 和各自完整小 overlay 供 root 独立冻结发布。此处只运行 rustfmt 和私有 Git tree 检查，未运行 Cargo、rustc、产品、测试或远端更新。该修订尚未证明实际编译成功。

下一轮仍从 common 开始，保留 31 正例 + 1 精确 parent 资源断言 + 两个真实 no-Lua build；helper 只更新实际 source 身份、文件 pins 和真实断言行号 667，不放宽 parser 或测试合同。normal O3 helper 暂停于源码就绪，等新 source 身份和实际门禁复核。

首个本地修订准备断言也原样保留：在 rustfmt 成功后，初版准备检查未考虑格式器补的末参数逗号，源码 inverse token 断言退出 1。改用恢复完整单一签名后的逐字相等检查后，最终准备退出 0；这不是编译或测试结果。
