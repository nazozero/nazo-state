# Native SET 实际入口与四个 Access 实参查找的可达边界

## 结论

当前 eb896/6abe 的 Native81 SET 并不走 ByteStore::put/store_bytes/upsert。原驱动在 driver.rs:554 构造 Native::new(ByteStore::new(shards))，在 :193 调用 Native::set。两臂 full Search 下实际源码路线为 native_put → search::order::borrowed_update → native_update_borrowed → update_observed_using → Table::update → Table::put。四个 capture_access(self.find(...)) 位于 exchange_heap、exchange_packed、exchange、upsert；这个普通 SET 路线没有经过它们。不能把这四处 Rust 实参求值直接当成本轮 Native81 SET 的原因或优化收益依据。

本次只读已有 Git 源与原驱动，没有编译、运行产品、读取 ELF 或修改候选。根代理另持有限实际机器码窗口；机器码是否合并、内联或消除某项工作仍应以那个窗口的结果为准。

## 完整普通路线

1. driver.rs:63–80 使用预先准备的 x/y 值；它们不以 0xff 开头。Native::set (:1431–1432) 调 encode_string 后进入 ByteStore 的 NativeBackend::native_put。这个值在现有编码器下为借用表示；不能把默认 trait 的 value.to_vec 路线误当实际 override。
2. native/mod.rs:990–994 在 search feature 下调用 borrowed_update。Cache::matches (:286–303) 已先检测 generation==0，此时不读 ArcSwap registry/moved；borrowed_update 保留外部 generation、matches 和源锁内 generation 再验证。准入失败或已有索引才进入原 indexed fallback。
3. 原普通无 Search 使用场景持一个源 shard TableWrite guard：ByteStore::update_observed_using :834–836 完成 hash/route/write。普通业务 key 不满足 search_metadata_key，执行 :856 的 t.update。没有为了此场景启动多键事务、排序 keys、复制输入 Vec 或查询 Search postings。
4. Table::update 的 compact 路径 :875–879 由 locate 同时取得物理 bucket 和 live EntryRef，检查 no_evict，并调用 guarded callback。Put 在 :889 将同一个 bucket 传入 Table::put。堆表的现有专门路径 :825–873 也直接编辑相同 entry，并非 upsert 包装层。
5. Table::put_tracking :1679 使用 capture_access(b)，传入的是已定位 bucket；这里没有新的 self.find 实参。关闭 Access 时其首句 heap.access.as_ref()? 直接返回 None；finish_access :588–590 仅在 Some(word) 时执行其自己的 find。无 no_evict 的普通值不走 :891 的 protected 分支。仍有 locate/live-view、callback、表示选择、touch 等工作，不能因此称为零成本。
6. Native borrowed callback 保留 expire_noop 与 has_subexpiry 检查 (:741–749)。普通永久 x/y 值没有 subexpiry；来源正常且未到期时，expired && lazy_expiry_enabled 的短路也须按实际机器码核，不声称源码文本中的每个判断都产生独立指令。
7. 完成写后更新 shard deadline hint（普通 None 无实际 deadline store），在源锁内 drop TableWrite，随后锁外 drop retired。common 使用原 before/after contribution 发布；candidate 的唯一 PublishedTable owner 移除了入口快照，退出仍计算一次 component contribution、比较三项并保持原 Totals/peak 发布语义。该变化没有将 SET 路由改为 singleton。

## main 与既有 singleton 对照

main 6b 的 NativeBackend::native_put (:118–120) 直接调用 ByteStore::set；后者 store_bytes (:278–287) 持 shard 写锁并调用当时的 Table::upsert。这个 API 覆盖层与当前 full Search generic old-value update 路线不同，必须在真实 Native 调用点核机器码。

独立 singleton 3213 在 native_put :993 调 replace_one。其 ByteStore::replace_one :1047–1071 保留原 generation/matches shell 与源锁内 admission；普通且不需要观察时直接 table.upsert_inner (:1062)。needs_write_observation 是 Access、Signals、Watches 的活跃判断 (:781–782)；活跃时进入独立 noninline observed continuation，索引匹配/竞态进入独立 indexed continuation。它也是有意绕过 upsert 外层四点之一，而不是把那四处表达式接入当前测试候选。当前 eb896/6abe 没有叠加 3213，不能将旧 singleton 面板的百分比复利到本轮。

四点的有效研究范围仍包括直接 ByteStore store_bytes/upsert 以及三个 exchange API；其调用者、实际额外 probe 和完整活跃 Access 合同应单独验证。源码可达反证不会否定这些独立 API 上可能存在的真实收益，也不为当前 SET 追加未经测量的成本估计。

## 源身份与验证边界

source-pins.json 固定 main、eb896、6abe、3213 的实际 Git header/tree/parent 和 15 个源文件全文 SHA256；source-excerpts.txt 是逐行来源。common/candidate 的 native/mod.rs、search/order.rs 全文相同，update_observed_using、Table::update、capture_access 函数体也已逐字核相等。

本次曾错误猜测 3213:src/byte_memory/search.rs 路径；git show 实际返回 128，随后按真实 git grep 的 mod.rs 位置读取。该只读失败保留在 source-pins.json，不是产品失败，也没有以重跑测试替代。所有最终固定源读取返回 0。
