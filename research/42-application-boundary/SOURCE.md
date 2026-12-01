# 普通命中与 80/20 覆盖写入的实际路径

审查对象为 Nazo-State `af3f425c13d345e168eddb91dec60ee53baee237`，以及 #71/#73 使用的官方 `kevy-embedded 7.0.0`。本地发行包的 `.cargo_vcs_info.json` 指向 `e756b61f68c90f889757914eed4ebe608e1ea0dd`，压缩包 SHA-256 为 `577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4`。构建关闭默认特性，启用 `core,persist`。测试配置使用手动 TTL 回收、`maxmemory=0`、`data_dir=None`。尽管配置的 `aof` 字段默认为 `true`，内存模式为每个分片建立 `aof=None`，普通 SET 没有 AOF 追加或同步。[构建收据](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304072358) · [配置](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/config.rs#L398-L415) · [内存模式](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard.rs#L92-L110) · [AOF 钩子](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_glue.rs#L47-L53)

| 路径 | Nazo-State | Kevy Embedded |
|---|---|---|
| 无 TTL 命中、回调读取 | `read` 对 16 B 键计算一次 `RandomState` 哈希，中间位选分片，`parking_lot::RwLock` 读锁下以该哈希查表、比较完整键并借出值。无 TTL 短路跳过时钟 | `get_with` 依据默认策略走共享 `std::sync::RwLock`。路由、分片内 `KevyMap` 的源码分别计算确定性 `KevyHash`，用低位选分片及探测起点。命中后比较完整键、检查过期、按值标签借出字节。无 TTL 同样跳过时钟 |
| 64 B 二进制值，从应用工作缓冲区覆盖现值 | 适配器先 `bytes.clone()`，把新 `Vec` 移交给 `insert`。单次定位后交换所有权，开锁后回传旧 `Vec` 并由适配器立即析构 | 公开 `set(&key, bytes)` 先取写锁，然后 `value.to_vec()`。恰好 64 B 走 `Str(SmallBytes::from_vec)`，沿用该堆分配，`ArcBulk` 仅在长度大于 64 B 时使用。现值在原槽交换，64 B 旧值在持有分片锁期间释放 |
| 读回独立所有权 | `read` 回调克隆 `Vec` | `get` 对借用的二进制值执行 `into_owned()` |

普通命中和混合负载的读取使用相同的锁内校验函数，检查长度、键、版本范围、尾字节。两端都没有读时对象分配、全值复制或 `Arc` 引用计数更新。独立所有权只属于单列的 `owned` 或预热、事后校验调用。[驱动与适配器](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304073158) · [Nazo 查找](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L217-L255) · [锁内借用](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L150-L157) · [Kevy 公开接口](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs#L54-L110) · [存储层读取](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/string.rs#L173-L197) · [探测](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-map/src/map_keyed.rs#L306-L334)

混合负载预载版本 0，每次覆盖写版本 1，重复写相同的键会产生相同字节。两端的普通覆盖写都直接交换旧值，没有“相同值即跳过”的判断。每次覆盖依然有一次新的 64 B 缓冲区分配与复制，并释放一次旧缓冲区。64 B 二进制输入也排除了 Kevy 的小整数编码。在该工作负载中，一个键第一次被写时字节发生变化，后续覆盖保持相同字节。对固定输入流，变化次数恰等于被写过的不同键数；本轮重放已按轮次精确统计。此比例随运行长度改变，不能外推至每次都产生新内容的应用。[固定输入重放](trace/README.md)[混合负载源码](https://github.com/nazozero/nazo-state/issues/71#issuecomment-7303669906) · [Nazo 交换与开锁](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L369-L425) · [Kevy 公开 SET](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs#L27-L36) · [值表示](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/string_set.rs#L32-L43) · [沿用分配](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-bytes/src/lib.rs#L183-L195) · [原槽交换](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/string_set.rs#L311-L324) · [旧值析构](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/bio_drop.rs#L48-L62)

#42 已对 Kevy 的分片和表探测复用低位做过双向控制。65,536 键、256 分片的原版命中平均探测 4.637558 个控制组，高位路由私有对照为 1.002029 个。这些数值有助于解释工作集和分片数敏感性，无法单独归因同一 ELF、同一工作集下的长短任务翻转。归因须额外控制入口、请求流、预载与调用线程的接触顺序、采样及系统噪声。[已完成的实测](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7267891134) · [历史分片复核](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7291648934)

## 编译后仍存在的一次应用层复制

本轮 Linux x86-64 研究 ELF 的 SHA-256 为 `520f56ba035434bfd9965147ebacc702f53439c1e3889ff412c6b149f627f17e`。通用适配器 `Api::apply` 的 `mix20` 分支选出 `read` 或 `replace` 后，在符号偏移 `+0x1a5…+0x1ce` 执行四条 16 B 加载和四条 16 B 栈写入，复制整组四个键。随后 `+0x1e2` 再次 `call Api::apply`。每笔操作只用首个键。两引擎共享这段路径，复制对象是键参数，读值仍为借用。单键入口将一个键和已选读写标志传给引擎，省去整组复制和第二次分派。符号总大小分别为 0x265c 和 0x6ae 字节，总大小包含其他操作和错误分支，不能作为每笔执行指令数。独立本地 #71 驱动重建 `interfaces`（SHA-256 `980728b25af9809954fcc45d3f6627b78bf6ba4c0ef6468d7992e00e8f5bbd0b`）在相同符号偏移出现这八次访存和自调用。两套二进制皆为本地重建，历史 CNB 运行中这组指令占用的时间尚不可辨识。[#71 原驱动源码](https://github.com/nazozero/nazo-state/issues/71#issuecomment-7303669906)

在上述固定研究 ELF 上可直接复核；若重新链接使地址变化，用第一条命令找到新的起址，再核对分支和调用。本项变更只涉及掌握单键操作类型的应用或验收适配器；两套存储库的公开接口和生产实现均未改动。

```sh
nm -SnC --defined-only "$ELF" | rg ' <app42::adapter::Api>::(apply|single)$'
objdump -dC -Mintel --start-address=0x7d6ce --stop-address=0x7d740 "$ELF"
objdump -dC -Mintel --start-address=0x7fbb0 --stop-address=0x8025e "$ELF"
```
