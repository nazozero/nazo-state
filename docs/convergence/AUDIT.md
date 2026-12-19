# 生产正确性、安全性与恢复审查

审查日期：2026-11-30。对象为本次最终候选；完整源码清单另行冻结。
本轮内部交叉审查不替代 V 的独立最终审计。

## 结论与实际修改

Store、durable、commit 的生产源码保持 F9。未修改普通读写、默认
RandomState、原生存储、事务锁序、TTL 语义、WAL 帧或 checkpoint 策略。
本轮相对 F9 只作两项有证据的收敛修正：

1. **目录创建失败后的同步重试遗漏。** 原实现只同步本次新建目录的父目录；
   前次创建成功而父目录 fsync 返回 EIO 后，重试会把残留目录当成已存在，
   允许后续写入 ACK，却没有重新同步此前失败的目录名称依赖。
   修复仅位于 `Journal::open` 的目录准备路径，9 行新增、2 行删除。
   每次 open 重新同步 canonical 父祖先链，再继续既有 WAL 与目录同步。
   代价是打开时的额外系统调用及祖先目录访问权限要求。
2. **移除未使用的 postcard 默认依赖链。** 生产只使用 to_stdvec、
   take_from_bytes 和 Error，use-std 已足够；关闭 default-features，
   保留 postcard 1.2.0，不升级依赖。锁文件删除 10 个包，不新增包。

这两项是正确性修复和依赖削减，不是性能优化结果。最终 ELF 必须重新固定，
不能继承 F9 的旧吞吐、CPU 或尾延迟。

## 目录同步故障：正、负对照

| 源码 | 注入 EIO 后的实际事件 | 结果 |
|---|---|---|
| 原 F9 journal | injected-eio → ack | controller 按预期拒绝：ACK 前缺失重新同步 |
| 修复后 journal | injected-eio → successful-resync → ack → successful-resync | 通过；重开恢复 key 1 → value 7 |

两个 helper 都实际编译并执行成功；旧源失败来自目标语义断言，
不是编译失败或超时。验证使用真实文件、公共 DurableStore 和仅用于正确性检查的
fsync interposer。它不用于性能采样，也不模拟设备掉电。
文件自身同步与父目录项同步的区别见
[Linux fsync(2)](https://man7.org/linux/man-pages/man2/fsync.2.html)。

初始正负收据和最终候选复验分别保存在 evidence 和 validation 中。
任何没有动态加载、/proc/self/fd 或目录同步能力的环境应报告 blocked。

## 审查覆盖

| 范围 | 核对的不变量 | 证据入口 |
|---|---|---|
| 默认安全与身份 | RandomState；一次查询 hash；完整 Eq；resident hash 仅复用定位 | CORE_AUDIT、碰撞/调用计数测试 |
| 借用与原生生命周期 | guard 覆盖借用；引用不能逃逸；无 Clone/Serde 内存要求；成功退休锁外同步完成 | compile-fail doc test、native/alignment/Drop 测试 |
| 单键与事务 | FnOnce；重复键拒绝；完整声明锁集和固定顺序；发布前 commit；增删后失效重定位 | 模型回放、有限并发历史、相反锁序、索引失效测试 |
| TTL | exclusive deadline；等待锁后观察；同事务一个时刻；setter 不复活；摘要仅保守跳过 | 期限竞争、失败摘要、饱和边界、native identity 测试 |
| 容量 | 逐分片显式 shrink；不额外 Hash/Eq；不改值/期限/WAL | capacity/reclaim 测试 |
| WAL 与 group commit | 单事务独立 frame；ticket 经 sync 才完成；错误/unwind 唤醒并 fail closed | 真实共享 sync、溢出、错误、leader unwind 测试 |
| Checkpoint | 全分片锁；temp sync → rename → directory sync；稳定锁 inode | checkpoint/重开/锁所有权测试 |
| 恢复 | magic/length/inverse/CRC/typed payload；仅不完整尾帧截断；未完成 Store 不对外发布 | corruption/torn tail/ACK SIGKILL/TTL恢复测试 |

详细内部审查见 [CORE_AUDIT.md](CORE_AUDIT.md) 和
[DURABLE_AUDIT.md](DURABLE_AUDIT.md)。审查没有找到第二个已确认生产正确性问题；
这不是“没有其他漏洞”的证明。

## 依赖安全检查

固定官方 [RustSec advisory-db](https://github.com/RustSec/advisory-db/tree/05e4504a7e156a2c313ce29dd5b4c15cd76ce1dc)，
提交时间 2026-11-29 22:07:58 UTC。扫描 1,570 个 crate 公告，
以 Rust semver 1.0.28 的 VersionReq 匹配 patched/unaffected/functions 范围。

| 口径 | F9 原锁文件 | 最终锁文件 |
|---|---:|---:|
| registry package 数 | 35 | 25 |
| 未撤回的 package/version 公告命中 | 10 | 0 |
| 说明 | 9 条 heapless unsound、1 条 atomic-polyfill unmaintained | 保留的 7 个 package/advisory 配对均在修复范围 |

旧版命中不能全部表述成可利用漏洞：heapless 的生产调用可达性未被证明；
RUSTSEC-2026-0579 的函数版本范围本身也不含 0.7.17，已单列这一差别。
本轮移除该未使用 feature，避免留下没有业务价值的有公告依赖。

这是固定官方数据库的版本匹配审查，不冒称执行过 cargo-audit。
未覆盖注册表 yanked 状态、未知漏洞、全部依赖 unsafe 源码证明或利用链。
精确锁文件 SHA、原始公告元数据、匹配输入/输出与 feature 图见
[evidence/rustsec-lock-review.json](evidence/rustsec-lock-review.json)。

另核验了本地依赖缓存与锁定 crate 包摘要及解包文件，结果见
[evidence/dependency-cache-review.json](evidence/dependency-cache-review.json)；
这检查防止私有竞品改版混入缓存，不能替代安全公告或源码审查。

## 最终正确性执行记录

Rust 1.100.0；生产输入在整个门禁期间保持一致：

| 门 | 结果 |
|---|---|
| fmt / strict Clippy | 通过 |
| no-default-features debug | 42 项通过 |
| all-features debug | 81 项通过 |
| all-features release | 81 项通过 |
| 目录同步重试实测 | 通过；旧源负控按目标断言失败 |

81 包含 79 个 unit/integration tests 和 2 个 doctests。全特性列表另有
5 个 ignored helper：4 个由相应父测试启动的子进程入口，以及新目录同步入口，
后者由独立故障 runner 实际执行。它们没有被静默算成普通通过测试。
命令、逐项日志、编译器与源摘要见 [validation/receipt.json](validation/receipt.json)。

验收工具另有 Rust 19 项与 Python 11 项通过、fmt 与严格 release/all-targets
Clippy 通过；3 个需外部 Valkey endpoint 的继承测试入口保持 ignored。
四引擎 41 项 smoke 原收据、一个 observer 进程的 8 phase 和一个 Nazo ACK17
SIGKILL 功能项均已验证。原收据还在不同目录解包后通过离线重定位检查。
最终构建核验 48 个 registry 包及 2,129 个解包文件；历史工具源与最终源的
差异逐项保留，不重新标注旧测量身份。详见
[acceptance/VALIDATION.json](https://github.com/nazozero/nazo-state/blob/e4eec39fc7a26b50b28a7426cb71bdc536774bb4/acceptance/VALIDATION.json) 与其中的原始收据包。
这些功能检查不完成正式性能、四引擎 12 项 crash 或 V 最终审计门。

## 明确保留的边界

- callback panic 只回滚 staged store changes，不撤销外部副作用或 interior mutation。
  Hash/Eq/Drop 不得 panic/re-enter；失败或 unwind 路径可能仍在 guard 存活时析构 staged 值。
- prepared 查询身份必须稳定；不保证值地址跨 growth/shrink 不变。
- resident_len、sweep、shrink 不是全局原子快照；sweep 预算不是耗时上限。
- 健康检查是当时的观察；不能阻止其返回后其他线程才开始的 I/O 失败。
  返回错误的操作可能已经持久化，须重开恢复后决定业务重试。
- state directory 与类型 schema 是可信输入。CRC32 不是认证；无加密、
  敌意 journal 内存配额、schema migration 或恶意文件替换防护。
- ACK 依赖 OS、文件系统、设备真实遵守 sync。SIGKILL 保留内核缓存，
  不认证物理掉电、控制器缓存故障或所有平台。
- 跨竞品 sync-success 单键、失败后语义、多键原子性、TTL 精度及同步前可见性分别验收。
  尚未完成的竞品 ACK-crash/物理资源/V 门不得用历史结果填为通过。
