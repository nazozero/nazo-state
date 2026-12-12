# A · D12 mixed consumer 最小检查点

- 基底：公开 `14271866608cc73d005b53294612c73168ba595d` / tree `4f626b243c9c3150b03fb1d11a6686d290907c44`；产品、R2、resume 输入不改。
- P/N：`c7218b73` / `53d5476e`；来源 run `48990330050` mixed receipt + 原 P artifact `16621331433`（run `48983086294` 原失败保留）。新 artifact ID 未知，不猜填。
- 方法：D `2738c1de`、driver `7e98d1d4`；保留12项原 indices/order，24 smoke + 288 AA + 288 AB，整体及双方 strata 原门，旧 D54/1728 不复跑。
- 接合：只读历史 producer 路径与当前 origin/new 文件分离；复用实际 D-link/cache checks；common/origin/verify 临时别名与 sys.path 恢复。旧 shard probe 仅为 producer 观测。
- 控制：`/workspace/scratch/c381dc448f24/typed-demand-r4-mixed-controls-r3.log`，8/8，0.045s；SHA256 `3a3bc3bd35c32f17d7878a5c2fcdb476cfee7884ba01e377f7c5cbe97faef571`。r1 为 import 边界 setup 失败、0 tests，日志保留；无产品执行。
- HOLD：execution=false，未知 artifact/receipt/ordinary 结果均待真实核查；根侧 review 前无来源资格。未编译、未执行 ELF/性能、未下载。
- 下一步：独审 mixed reader；根侧核首轮 ordinary/owned 与 cache 实证、填写外部 review，再决定 D12 执行资格。无自动采用。
