# Typed lifecycle：从 R2 链接断点续接

**源码接口已独审，根侧放行首次有条件续接。** 实际链接、缓存与来源机器门仍须
在同一 job 通过，才允许普通测量；本提交不包含任何实际链接或性能通过声明。
本轮普通结果不会自动采用产品。具体冻结输入与来源证据见首次 REVIEW.json。

## 真实断点与唯一旧输入

R2 `d497d587b68a35388b5d02838c7069befcfa99c5` 的
[run 48983086294](https://github.com/nazozero/nazo-state/actions/runs/48983086294)
在 baseline D driver 的 `env!(CARGO_PKG_VERSION)` 处失败，N 没有开始，0 timing。
原 P 三个普通 ELF 与 268 项 reported link inputs 已保留。旧 `complete=true`
只表示该 P 产品/普通 driver 构建完成；`extra_inputs_complete=false` 与
`HOLD_BUILD_FAILED` 保持原义。

- 原 payload：artifact **16621331433**，`typed-lifecycle-elf-48983086294`。
- API archive bytes：`428485607`；API digest：
  `20f62126b3eb2a603a331211cb687fbd8950f3c0896f614440880115b0664bca`。
- 小 audit：artifact **16621750326**。冻结文件 hash 与原三个 ELF hash 见
  `frozen-resume.json`，不在后继产物中再复制原 metadata 正文。
- P：`c7218b734c300c207c6f69959338aad2eb4e9fb3`；N：
  `53d5476e0b152e5581ef0699f5bdbab9110ea0a7`。

Workflow 在第一次新增 REVIEW 的提交、attempt 1 中核对 API 元数据，再一次性
下载这个固定 artifact。下载后的三个 ELF 与 268 个文件逐体校验；API 的 ZIP
digest 与解包后的逐文件核验分开记录，不宣称本控制器重新取得并哈希了 ZIP 正文。

## 续接顺序

1. 核旧 producer、失败状态、source/actual rustc、fresh 证据、原 ELF 和 ledger。
2. 安装 Rust 1.100.0；核原 `rustc -Vv`、Cargo 版本及 launcher ELF bytes/hash。
3. 记录本轮 sysroot/std、rustc-driver/LLVM、cc/ld/ldd 的实际身份。
4. 用旧 ledger 的 `source_paths → retained_path` 做显式 relocation，仅链接
   P 的 D driver、两个 cache oracle 和一个 shared wire。P 的 core/service
   Cargo 构建入口被禁止；七份 D Rust 源没有修改。
5. `CARGO_PKG_VERSION` 由原 Cargo metadata 中**实际 service artifact 的 package
   ID**选择，作为显式编译环境传入并记录。已观察原值为 `0.1.0`，代码不硬编码。
6. 原 P native driver 在本宿主重新查询 `shards`；旧历史 `256` 单独保存。
   新 N 自己的 metadata 决定其版本，自己的 fresh source/target 完成首次默认构建。
7. 两臂实际 O3 Embedded/TCP cache exact 通过、profile/来源/ELF/链接证据通过机器
   核验后，同一 job 直接运行原普通 15 格：4 AA + 4 AB，最多 240 窗口。

原的 AA 资格、AB 提示、CPU/headroom、P99 样本要求、配对顺序及失败保留不变。
不重试失败窗口、不替换异常、不自动采用。只有完整的一小时原测量预算仍可用时
才启动 timing；原 build budget 为 18,000 秒，本 job 软 envelope 为 19,800 秒，
workflow 上限 360 分钟，为保留新证据留出时间。

## 混合 producer 身份

新 receipt schema 为 `pr158-typed-lifecycle-mixed-producer-v1`。每个 executable
明确属于 `origin` 或 `new` namespace。原 P 三个普通 ELF 只引用旧 artifact，
不能替换为本轮新编译品；P 原 manifest、路径、fresh 和 producer 保持在原空间。

本轮 baseline manifest 是明确标识的 **link/execution view**，没有
`build_anchors`，不会将历史 P 伪装为本轮 fresh build。它只记录新 relocation、
实际额外链接命令、版本环境、当前 host probe 和 cache 结果。N 则保留其本轮
actual source/target、first-party fresh=false 与原 R2 单臂 cache 验证。

268 项包括 130 rlib、130 rmeta、8 proc-macro so，**不是整个工具链闭包**。
原材料没有完整的旧 sysroot/std/CRT、linker 和 rustc-driver/LLVM 身份；新记录
明确不声称其与历史工具链全部字节相同。原 first-party 命令没有额外 native
搜索路径或 `-l`，也没有已经识别出的缺失 native archive；实际新链接失败仍原样
保留，不能通过重编 P 或改变 profile 绕过。

新 output 只上传新 P extra、N 的新输出、机器资格与普通测量/失败。旧 payload
目录和原 API metadata 临时文件不在上传路径中；原证据通过 artifact ID/hash 引用。

## 可审查接点

- `origin.py`：只读原 producer 与 268 输入；explicit relocation。
- `build.py`：继承 R2 builder/owner；禁止 P build，只补 P link，并首编 N。
- `verify.py`：新 mixed schema；历史 P 与本轮 N 分开验证。
- `ordinary.py`：原 measure / measure_child 的薄入口，只换来源加载与 schema。
- `resume.py`：同 job 的冻结构建、机器资格、普通 15 格顺序。
- `test_resume.py`：纯 Python 控制，不调用 compiler/product/download。

配置、review 和所有 helper/workflow bytes 均须冻结。`REVIEW.json` 自身通过
单独 SHA 绑定，排除自引用 input map。默认 HOLD 和模板不能启动实验。仓库现有
普通 CI 仍可能因发布分支而运行；本门只管这份续接实验。

D12 保持 HOLD，不属于本次执行入口，后继须接新 mixed 来源，不能继续声称原
失败 R2 具备完整 receipt v2。
