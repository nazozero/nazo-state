# 嵌入式远端 TS Memory：最小新驱动与正常链接增量

**当前只有源码、静态检查和 rustfmt；没有 Cargo/rustc 编译、产品执行或性能结果。** 本包固定 c776/ec86，不扩大成 local、Write/Sync、no-Lua 或多 peer 矩阵。此驱动使用公开产品 crates 和 RESP codec；测量代码没有新增第三方依赖，不能称为只链接 std 的 ELF。

## 固定的 18 cell 合同

`plan.json` 固定两个入口 `command` / `request`，各 3 block，顺序仍为 `p0,c0,p1`、`p1,p0,c0`、`c0,p1,p0`，共 18 cell。p0/p1 使用同一 parent driver/server ELF 和 inode，peer 为一个 fresh 正常 full Memory 服务，嵌入式 coordinator 是 `ByteStore::new(4)` + `EmbeddedCommands::memory`。驱动只允许两种 API、owned peer 的 loopback port 和新输出目录，没有可调 calls、time、series、validation 或 feature 开关。

每 cell 固定 1,024 个同步完整 TS.MRANGE 调用，P1 闭环，300 秒 cell deadline。外层拥有者必须把 300 秒应用于该 cell 的 spawn/准备/两次观察 barrier/测量/最终核验/退出全过程；驱动也检查其启动起 300 秒。stdin 等待沿用旧 barrier 机制，不增 stdin 后台线程，其硬阻塞期限由外层所有者保证。达到期限、少于 1,024、任何错误或 final state 不符均为失败，不能缩小工作集或扩大时限补过。

这是嵌入式公开 API 的完整调用成本/闭环吞吐，不能改名为旧 TCP 2,000/s 开环公平性或最大并发吞吐。每个 cell 的 P99 样本数为 1,024，不跨 cell 池化，也不把 phase/whole-batch P99 与单调用 P99混淆。

## 驱动的真实路径和 oracle

全部嵌入式 setup、topology、测量、DBSIZE/PING 都走所选的公开 `EmbeddedConnection::command` 或 `request`。计时请求的 argv 和 RESP frame 在计时前准备；command 入口仍承担产品内部参数复制，request 入口仍经过公开 RESP 解码。不直调私有 native transport、Engine 或 storage 查询函数。

peer 由将来的 controller 启动并拥有，驱动只连接其传入的 loopback port。驱动通过公开 TCP 命令准备原 128 series × 128 samples、labels suite=fair、COUNT128、DB0、600000ms TTL、64 个原 KV key 和 pulse key。fixture keys 是从原冻结 `choose_key` 纯函数生成的同一 128 个远端 slot key；`fixture-receipt.json` 和 `fixture-keys.txt` 绑定所有 bytes/slot，未发任何产品请求。

准备阶段分别核验 peer local 完整 TS 响应、嵌入式 local 为空，并保存 128 个 source DUMP。双方设置原密码，AUTH→SELECT0；使用默认 ACL 的原身份语义。显式 topology 仍为两个 id a/b，own id 分别 a/b，两地址均为唯一 owned peer 的真实地址；collector 按 own id 排除一项，仅联系一次远端。源码中 `Topology::distributed` 要求 `shards.len() > 1`，因此不能简化成一项 topology。这里只研究单远端 shard，不推广成多远端结果。

固定一次嵌入式远端 preflight 后发出 `ready`，等外部采样/放行，再执行 1,024 次。每次用公开 RESP codec 完整解码；精确检查 128 个唯一 key、一个指定 label、每键全部 128 个整数时间戳和 RESP2 simple-string 数值。只允许最外层 key 次序不同；不截断、不抽样、不只比长度。fixture 用 1000..1127 和 1..128，保留 Lua legacy 可比边界，不宣称大于 2^53 也等价。

原始 `calls.csv` 保存每次 begin/API return/验证并释放 reply 后的时间、bytes、exact。API-only 与 API+validation 两种延迟分开计算；整体测量 elapsed 包含调用间开销。测量结果在内存暂存，循环结束后写 CSV，再发出 `measured` barrier；正常错误也写已记录调用和失败正文。异常进程强杀可能无法写出内存样本，必须以整个 cell 失败保留，不能把缺少 CSV 的行当成未实际发生的工作。

外部 CPU 边界从 ready 放行到完整读取 measured marker，包含记录输出等 harness 成本；driver 生命周期 CPU另报。peer CPU、driver/全部 in-process scoped TS 线程 CPU、两者总和必须一起报告，不能只报 peer 节省。observer 的完整行读取锚点应立即记时，再写日志/JSON，沿用已经修正的 growth observer 方法。外部 smaps/Anonymous/线程快照只在 barrier 时读取，不能插入每次 API 调用。

测量后继续逐 key 比较全部 DUMP、核验 PTTL>0、64 KV/pulse 不变、peer PING、embedded DBSIZE0/PING，再顺序 drop embedded connection/runtime/store 和 peer connection，最后写 `complete.json` / `finished`。必须实际 driver exit0、peer wait/reap、outer group quiescent；`complete.json` 本身不能替代这些所有者证明。驱动没有另起产品 server、观察线程或子进程。

## 正常构建的最小增量

新 workflow 是明确的增量研究工作流；它 checkout：

- `harness`：原 normal helper `0030ed83d44f147963fa3fa2c663ad7f94fbe662`，tree `9a54b5a68b849a7865b3a592bcf8860d4b03f48c`。
- `source`：原 parent c776 或 native ec86。
- `addon`：将由根代理审核发布的本包新 helper commit。

原正常 helper 的所有正文、原编译命令、profile、原五个 driver 源、source/cache/output 路径和原六个 ELF 先按原 `ci-build.py` 完整构建、证明所有 writer 已关闭并归档。原 normal upload 步骤保留。原 recipe 不拷贝重写，不关闭任何 feature，不生成测试专用 server，也不从历史不完整 build 借 rlib。

随后 `link_driver.py` 才在仍存活的同一个正常 rlib closure 上新增第七个 `embedded-ts-driver`。它要求原 Cargo/helper/全部 stage 正常成功及 group absent，核对原 c776/ec86 和 normal helper 实际 Git 身份、完整 profile/features 和源码 pins。链接 argv 直接来自该次实际 `control-commands-driver` argv，只替换 Rust 源路径与输出路径；逆变换必须完全相等。O3、CGU1、ThinLTO、debug1、两个产品 crate 的精确 rlib、所有 -L 路径和原 `--cfg embedded_commands` 保留。

链接前后完整重哈希原六个 ELF 和全部实际 rlib/so closure；原 manifest 本文不变。编译器 `-Vv` 与原 normal receipt 逐字相等。新编译由旧 flat `run_owned` 管理，SIGINT/SIGTERM 进入清理；无法证明 writer quiescent 时只归档顶层失败回执，不扫描或打包可能仍在写的 ELF/log。正常 quiescent 失败保留 stderr、exit、源、命令和部分输出，不把任意失败当门禁成功。

这个增量是新 driver 链接合同，**不是整个 helper 的身份替换**。原六个 ELF 仍是原 artifact，侧包只含第七 driver 与新的实际证据，不重复归档 rlib。新运行的 Actions head 是 add-on helper；其中原 normal producer 的 `harness_head` 是 0030。后续审计必须分别绑定这两层身份和新 run，不能把旧 run48944076503 的结果搬过来，也不能机械套用“run head 必须等于0030”的旧 reader。

## 当前交付状态与后续边界

`workflow-inverse.json` 证明移除新增 checkout/link/upload 和新工作流标签后，原 normal workflow 所有原步骤保留（唯一 checkout 说明增量是显式固定原0030）；`normal-reference-pins.json` 来自实际 Git 原 helper 正文。`source-index.json` / `source-pins.json` 冻结新源码。工作流分支仅研究用途，不创建 PR、不改 #158 ref、不合并。

当前 `driver.rs` 已经绝对实体 rustfmt 解析/格式化；**没有 typecheck 或链接成功证明**。下一步是根代理源码审核和新 CI 编译。真实 18 cell controller/raw reader 尚待编译产物与根调度后衔接：可复用现有 DefaultServer、flat owner、阶段握手/原始 proc 取证，不需要新通用框架；必须保持此固定 18 cell 合同，先做每臂固定准备/公共 API preflight 的真实核验，不能把正常编译当性能通过。
