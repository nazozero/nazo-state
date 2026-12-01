# GETDEL 源码消融与正确性收据

## 固定输入

基线为 `af3f425c13d345e168eddb91dec60ee53baee237`。候选仅提前结束查找未命中的分支，直接使用命中记录完成移除、锁内的存活判断、解锁及原生返回。无期限值跳过读时钟。两版均在锁外销毁被移除的键及过期值。现有借用受同一分片锁保护，所有权只交给成功取得该记录的调用者。默认安全哈希、分片映射和公开返回类型相同。[源码补丁](candidate.patch)

| SHA-256 | 基线 | 提前返回 |
|---|---|---|
| src/store.rs | 42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053 | 33407ab403350c61c2966557e805e30e1efc2e8893ce96de837c1d9894ad110e |
| #71 interfaces ELF | 980728b25af9809954fcc45d3f6627b78bf6ba4c0ef6468d7992e00e8f5bbd0b | 374dbc94e257cd2abd01f013a0e02adab3b5dd3ff6f33292eab326bba7d587b8 |

## 完整驱动的符号

Rust 1.100.0、release、ThinLTO、一个 codegen unit。对实际 #71 二进制以 nm -S 及 objdump 读取 `Store<[u8;16], Vec<u8>>::remove`。基线起址 0x6c110、长度 0x2be（702 B）。候选起址 0x6c130、长度 0x2a9（681 B）。Api::apply 中 DELETE 和 GETDEL 的两处 call 都指向该符号。基线两处 call 位于 0x871bf 和 0x876e2，候选位于 0x871cf 和 0x876f2。[完整驱动构建](build.sh)

无期限命中路径中，基线执行下列五条指令，候选删除了这组存在性判断。原生返回、期限与锁释放本身仍各有独立路径。符号总长度包含缺失、到期、慢解锁和展开代码。

```asm
0x6c28a  cmp  $-1,%r12         # 检查中间 Option 的 Vec 容量哨兵
0x6c28e  je   0x6c2ce
0x6c2df  xor  %r13d,%r13d     # 保存命中状态
0x6c2f2  test %r13b,%r13b     # 解锁后再判一次
0x6c2f5  je   0x6c300
```

第二个单独构建的同类型调用者用 `#[inline(never)]` 返回公开 API 的 Option<Vec<u8>>。同一符号起址 0x1bc20，基线长 688 B，候选长 656 B，也观察到上述两次条件判断的消除。完整路径吞吐和 CPU 取实测数据。

## 正确性

在 af3 源树上应用本目录补丁，离线执行以下命令。测试覆盖非 Clone 原生值、最后一次借用与竞争移除、TTL、事务及持久化。15 组测试结果合计 81 通过、0 失败、5 项按仓库默认忽略。测试进程正常退出。PR #72 的独立错误路径测试和结论由其原始 Checkpoint 固定，本次使用 af3 的测试集合。

```sh
CARGO_PROFILE_TEST_DEBUG=0 cargo test --offline --locked --all-features -j 3
```
