# 首次 owner 门失败与追加工具修正

首次 remote `bf7a18166e8f6473c1b9050f80024cac82bc8401`、run `48821253991` 原样保留为 failure，没有重启。job `150110387745` 的原解码日志、完整执行 receipt、artifact 元数据、库存及小审计随本提交保留；原 ZIP 为 artifact `16544176804`，181,666 B，SHA-256 `07a4166e5c7b39300234307d979a11b2942bba70f610fd56a605467196d7d202`。

真实失败点在构建后的证据解析。build 命令 exit 0、`build-finished success=true`，已经产生唯一 O3 unit-test artifact；但 Cargo `-vv` 把 182 行带 `[package version]` 前缀的 build-script 输出混入 stdout。首条为第 4 行 `[quote 1.0.47] cargo:rerun-if-changed=build.rs`。旧工具逐行 `json.loads` 在此报错。原 stdout 同时包含 1,183 条合法 Cargo JSON 对象（162 artifact、995 warning message、25 build-script-executed、1 build-finished）。995 warning 属于原编译输出，未删改为无警告记录。

该首次 dedicated run **没有执行 list 或 exact，没有复制或上传 test ELF**，不能算作 batch2 实跑通过。原 public/ordinary 对话也不能从此 run 推断已执行。既有普通 CI 的运行结果另记，不能代替所需 O3 exact。

修正沿用既有 `completion_count_gate/common.py::read_artifacts` 的 JSON-object 识别原则，并进一步只接受 Cargo 形式的 build-script 非 JSON 前缀。真正损坏的 JSON（含前导空格）继续直接失败；未知非 JSON 行、缺少/重复/失败/非终态 build-finished 均拒绝。原完整 stdout/stderr 保留，不丢弃 build-script 内容；新 receipt 记录分类计数。runtime features/profile、唯一 rustc 命令、实际 ELF、test list、named exact 与 12 条真实事件/时序的校验均未放宽。

修订解析器对原始失败 stdout 的只读复核成功：重新得到全部 162 个 artifact，验证唯一 server unit-test 为 O3/debug0/test=true、三个运行库的完整 features/O3、实际 rustc 的 O3/LTO off/CGU128/完整 features。由于原包没有 ELF 本体且未执行 exact，这只证明修正能解析原构建证据。

新增 8 条混合输出/损坏 JSON/终态反证，合计 32 条轻量控制通过。本次没有改 Rust、gate 调度、公共对话、产品功能或性能参数；`owner_tests.rs` 的 SHA-256 仍是 `b89d566f2bc25853149417389ef85e59dfaababac717155c69b670fcfe93e9c2`。新的源版本须由独立 Actions 完成 O3 exact；不取消或重跑原 completion 性能 run `48813408572`。

原完整 build.stdout（3,306,814 B）和 build.stderr（464,753 B）保存在原 ZIP 与 `original-build-log-locations.json` 所记执行环境文件中；本维护提交保留位置/字节/SHA 收据，避免复制多 MB 的重复日志。原包可从 [run 48821253991](https://github.com/nazozero/nazo-state/actions/runs/48821253991) 的 artifact 下载；原 archive 的 digest 已与本地重哈希匹配。
