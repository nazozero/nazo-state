# 4418cf26 的独立服务冻结复验

实际运行时提交 4418cf2685dcedfa5831b2ae2d3f773f25363cc7，tree 13f12b399022405d27233b9645285ee746c9fd1f。由完全独立的 checkout、空 Cargo target、Rust 1.100.0 的 cargo build --locked --offline --release -p nazo-state-server 所得整个文件 SHA-256 与交付物完全一致，为 1d93382ad3be4d2bb115c6e70075c3ca5c60f1381cd994e34587044db5b6b1e5。前一运行时 0c263b82（与此前验证的 cf3dc2f5 运行时源码相同）服务 ELF 为 28be87fd58763d4ddf1d0ac8f411ff1455a452de09ad1b9d3db67cd84527b2ba。归档同时保留 main、此前冻结及最终服务三个 ELF。

## 可装载字节

12 个 ELF 程序头逐字节相同。1,062,432 字节 R/E 段以及末尾可写 data 段逐字节相同，.text 的 1,062,333 字节共同 SHA-256 为 494e3bae57ae69a5e3ccba20bf39cdfc95f0b50f199784920cc2e920a12ee2f1。.rodata 的 62,753 字节、.eh_frame、.rela.dyn、.data 及 GOT 都相同。

四个 PT_LOAD 段只有 42 个文件字节发生变化。首个可读段变 21 字节，其中 20 字节为 GNU build-id，1 字节属于 ELF 头的 e_shoff，后者随不可装载符号字符串表缩短而向前移动 48 字节。RELRO 所在段另有 21 处，按 R_X86_64_RELATIVE 重定位解析后，每处都属于 Rust 源码位置结构，路径均为 src/byte_memory/mod.rs，列未变，行号增加 7；两份 Git 源码所指语句逐条相同。运行时异常诊断会显示新的行号。未装载的 .symtab/.strtab 也有变化。以上结论只涉及这次编译的 TCP 服务，直接使用字段更新的 Rust 调用者另有实际代码变化，详见独立的 field-consumers 实验。

## 跨版本、故障和应答

- main 和 4418 双向各 8 格覆盖 Write/Sync 的四种写入、重开模式组合，并各自覆盖有/无 checkpoint。实际 SIGKILL 和二次重开共验证全部 16 格。键集包含空键、二进制键、长键、空值、512 KiB 值和保有期限的值。
- 每种持久化模式确认 4 个完整的事务帧，重启读到确认的状态；每种模式另在 20 个尾帧偏移处截断、重开并验证完整前缀，且对完整但 CRC 错误的 WAL 拒绝启动并保留原文件。
- 内存、默认 Sync、显式 Sync、Write 通过真实 TCP 确认、同连接管线、慢读端和屏障检查。每种模式核对 64 次递增和竞争慢端的 256 个大读取。Linux admission 26 项全部通过。另测 Write 的 NZSYNC 失败、封停其他读者与后缀抑制。
- 独立系统调用故障矩阵含 Write/Sync 各两种情形。对已确认 41 的计数器，首个 WAL 头 write 报 EIO 时两者都未确认增量，重开均为 41。真实 fdatasync 成功后注入 EIO 时，Sync 的 INCR 返回错误，最后成功确认是 41，重开读 42；Write 先确认 INCR=42，NZSYNC 返回错误，重开读 42。四格都核验报错后的同连接后缀未执行，另一连接被封停。

## 实际 TCP 负载

三份 ELF 分别复制到同一 ext4 目录，每次独立启动单个进程，6 对交替顺序，合计 72 个服务进程。以下为 4418 成对墙时之比和负载后进程 PSS 差。四连接 SET 各为 16 KiB 热键；Memory/Write 改换内容，Sync 重写同一内容。counter 使用 64 个 8 B 键、深度 64 管线，每进程校验 32,768 个计时递增及热身回复。服务/客户端使用本次亲和核，文件系统、ELF、客户端和驱动的完整标识见 tcp/identity.json。

|操作|墙时 / main|墙时 / 前一冻结|PSS 比 main，KiB|PSS 比前一冻结，KiB|
|---|---:|---:|---:|---:|
|Memory SET|1.194|1.098|+112|+20|
|Write SET|0.971|0.880|+118|0|
|Sync SET|0.940|0.905|+89|+46|
|Memory INCR|1.069|0.969|+98|+82|

本次时序与 PSS 差保留为实际观测。前后冻结服务的指令页和普通状态相同，六对采样中的比例不足以把这些变化归因给字段回滚修改。相对 main 的固定驻留及小键计数器仍未满足全面优于原实现的目标。

elfcmp.py 和 locations.py 可从随附 ELF 重建差异定位，locations.py 还会核验真实 Git 语句。fault_ack.py 接受仓库、最终 ELF、JSON 输出三个参数。stock-drivers 保存原版复验输入，依赖项目目录结构的驱动应从 4418 的仓库对应位置运行。elf-comparison.json 提供所有段和节的原始散列、区间及字节，locations.json 提供 21 处的源语句，tcp/processes.jsonl 保留每个进程的原始观测。
