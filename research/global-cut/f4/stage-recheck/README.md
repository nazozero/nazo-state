# 保留已确认 stage 的首次失败证据

受测研究组装的首次重开现在会在遇到损坏的已提交帧时返回错误，第二次重开继续拒绝。对报错分片，AOF 和 stage 的 SHA-256 在两次失败后均与打开前一致。用故障注入前保留的原始 stage 单文件替换受损文件，256 个键的已确认最新值随即全部恢复。[实测记录](check.txt)

**补丁归属。** 增量只改研究私有副本 `kevy-persist 7.0.0/src/aof_stage.rs` 的 `Aof::recover_stage`。该版本在原来的扫描中就能区分坏帧、日志不匹配和合法前缀。补丁在 `adopt` 可能向 AOF 追加合法前缀、`open_stage` 可能重建 ring 之前返回 `InvalidData`，并拒绝现存但无效的 ring header。新库首次创建 stage 仍正常。没有新增磁盘格式、写前日志、备份文件或第二遍扫描。[增量](stage-recovery.patch)

现有 Nazo 自有入口无法通过官方公开 API 独立实现这项提前拒绝。`StageRing` 和 `Recovery` 是 `kevy-persist` 的私有模块，公开的 `open_stage` 已完成恢复和重建后才向调用方报告 `torn/discarded`。这里给研究组装加了一份独立的路径依赖。实际分发必须携带或维护这份依赖修订，或者由上游增加所需 API。程序中的官方 `kevy-embedded 7.0.0` 仍依赖未修改的 registry 版 `kevy-persist 7.0.0`。冻结版组装、官方比较输入及运行时配置均原样保留。[依赖和 ELF 身份](identity.txt)

| 控制 | 结果 |
|---|---|
| 首个待恢复帧 CRC、第二个帧 CRC、错误 header、错误日志归属 | 每种都拒绝两次。报错分片两个文件的内容相同，换回原 stage 后两次验证通过 |
| 第 7 片出错，其余分片健康 | 同样保留报错片原件并恢复全部键。已先打开的健康片可以完成自己的正常重放 |
| 每种 64 B、4 KiB 写入 8,192 次后 SIGKILL | 原二进制产生的两份库，各由修订版连续重开两次，256 个键最新值均正确 |
| 写入前 EIO | 直接路径和 stage 大记录旁路仍拒绝失败写及后续读写，关闭后可恢复先前值。[控制](eio.txt) |
| 单写者 32,768 次 64 B 健康写入及最终屏障 | 原版与修订版均为 8 次 write、内核记账 6,995,968 B。业务写入和映射提交代码未改，未把计数相等推断成延迟完全相等 |

此结论限于已测的单分片阶段文件故障。它不提供全库恢复事务、物理掉电保障，也不为上游宽松的 stage 退休语义提供永久替代。原报告中的损坏反例仍描述冻结版本。

## 复现

在含固定提交 `a71b8e24` 和冻结 `os-admission` 材料的仓库中，用 Linux、Rust 1.100、Git、C 编译器、Python 3、patch 和 Cargo registry 或对应 vendor 运行：

```sh
sh reproduce.sh /absolute/frozen/os-admission /absolute/existing-scratch /absolute/new-result
```

脚本核对官方源文件 SHA-256，从原始依赖建立私有副本，并分别构建原程序与修订程序。两个可执行文件都只存在于临时构建目录。已测修订版 ELF SHA-256 为 `bd74ab141b87dc83d20b00b0df32a92b53df67753f299a126e510c2511061f79`。
