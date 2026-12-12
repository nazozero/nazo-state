# Lazy R5 正常闭包补充核验：原失败与最小 r2 审计修订

原四 phase 实际结果是 0 / 0 / 0 / 1；第四 phase 的 owned 子进程已 wait、进程组 absent，无 timeout 或信号。失败在旧 `audit_closure.py:68` 标签全表断言，原 reader、索引及实际 stderr/exit 均不更改。两臂各六个 ELF 全文已经原 ingest 和独立 normal audit 校验；本次不重读 ELF、不改产物。

## 准确原因

旧 EVALSHA addendum 的 `fetch-locked` 是 builder 内受控 stage。本次实际 helper 088747 复用原 Usage/TS 配方：locked fetch 在 workflow 独立第 6 步，builder 内只有 10 个 stage。已重新从真实 Git 读取 build.py 与 workflow 并逐字核对本地冻结源；两臂 actual execution.json 标签均严格相同。冻结 workflow 仍执行 `cargo +1.100.0 fetch --locked --manifest-path source/Cargo.toml`，小 Actions job API 中两该步骤均 success。API 事实不冒称 inner builder 的 owned 退出证明或独立原始 fetch 日志。

## 最小修订

另建 `normal/audit_closure_r2.py`，只把明确的 stage 合同改为实际配方的 10 项、normal 索引 4、五 driver 切片 5，并将结果 schema/输出名改为 r2、总阶段数改为 20。没有接受任意标签、可选 fetch、跳过 stage、降低 fresh/feature/source/owner/log/driver 断言。实际 rustc/Cargo 三 producer 的完整 join 不变。

另建 wrapper `run_normal_owned_r2.py`，仅把第四 phase/脚本身份换为 r2；原 owner 正文、deadline、环境与 CPU8 保持。原三个 phase 的名称保留，但它们的 existing output 防重跑规则不变，本轮只允许执行 `normal-closure-addendum-r2`。原 63e9 准备索引、四 phase 原收据及旧文件逐字保留。

修订只完成 AST 与源码精确差异核验，尚未执行 r2 审计；待主控审查调度。原 README 中“22 个受控阶段”在本次配方范围内错误，本说明纠正为实际 20 个，旧 README 保留历史字节。生产、Cargo、正常构建 recipe、五 driver 与六 ELF 合同均不变。
