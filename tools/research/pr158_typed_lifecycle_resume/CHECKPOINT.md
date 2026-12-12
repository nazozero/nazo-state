# A · typed link-resume 最小检查点

- 基底：`d497d587b68a35388b5d02838c7069befcfa99c5`；独立后继控制器，R2/产品/D12 未改。
- 原失败：run `48983086294`，P D `CARGO_PKG_VERSION` 缺失；N 未构建，0 timing；原记录保留。
- 原输入：artifact `16621331433`，P 三 ELF + 268 reported inputs；audit `16621750326`。固定 pins 见 `frozen-resume.json`。
- 产品：P `c7218b73`、N `53d5476e`；P 禁止重编，只补缺失 links；N 首次 fresh 默认构建。
- 新来源：mixed schema；原 P 只读引用，新 P extra/N 分开命名空间；不重归档原 P 正文。
- 冻结规则：原 ordinary15/4AA+4AB/240；source/profile/cache 机器资格后同 job 首筛；performance_accepted=false。
- 控制：`typed-link-resume-controls-r2.log`，6/6，0.022s；SHA256 `e5430588d8b2ce81db9923ce38777f61625b4f0491e67cb07437c69ce94b8467`，位置 `/workspace/scratch/c381dc448f24/`。仅 Python 合成/静态控制，P probe 同 N 的 `server_cpus`/30s 已覆盖；原 R2 harness 逐文件一致。
- 接口资格：Counter 整链独审通过；root于 2026-12-12 15:14:46 UTC 批准条件首跑，REVIEW绑定启用后的真实输入。未宣称实际链接/缓存/性能通过。
- 下一步：首次 job 单次续接并先核真实机器门，不重跑原 job；旧 P sysroot 整体字节未留证，新增 links 的当前工具链单独记录，不声称旧完整工具链等同。
