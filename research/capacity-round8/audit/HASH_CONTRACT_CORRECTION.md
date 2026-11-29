# Q8 哈希合同更正：相同 crate 来源不等于相同字节哈希算法

## 更正结论

此前 REPORT、HARNESS_REVIEW、INFERENCE_LIMITS 中“同一 FxHasher 家族”的概括不够准确，容易使读者认为双方的哈希算法已经控制为相同。实际固定 7.0.0 源码明确区分两条路径：**Nazo 的本轮适配使用 `std::hash::Hash → kevy_hash::FxHasher`；Kevy 公共 byte 路径使用 `KevyHash<[u8]> → hash_bytes_pipelined`。** 二者不只是输入编码或路由调用次数不同，字节混合算法本身也不同。

更准确的表述是：两边均使用 `kevy-hash` 提供的可信键、非随机快速哈希实现，但 Nazo 是 legacy `FxHasher`，Kevy 字节路径是 `KevyHash` 的 pipelined 实现。Nazo 生产 `RandomState` 默认保持不变。本次修正仅涉及证据解释，不改变测量实现。

本复核在完整采集尚未完成时进行，未读取性能样本，未编译或执行引擎。审查者此前参与 Kevy 源码审查及 runner 编写；这里明确纠正先前审查中的过度概括，不将本记录称为外部独立审计。

## 实际固定文件与 SHA-256

依赖根路径为：

```text
/workspace/scratch/f24e11454917/toolchain/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/
```

下列文件重新核对为 registry 的 **7.0.0**，SHA 与原 [KEVY_SOURCES.json](KEVY_SOURCES.json) 相同；同时逐字节比对 `.crate` 内成员，压缩包 SHA 与本轮 `bench/Cargo.lock` checksum 相符。不是更新版工作树。

| 相对上述依赖根的文件 | SHA-256 |
|---|---|
| `kevy-hash-7.0.0/src/lib.rs` | `ed0eb918c7e9f3af94d13d6dd91f32b38b234f0aee43a46b0eccdc32823a9dcc` |
| `kevy-embedded-7.0.0/src/shard.rs` | `084616f677ced3439779e8a9f881fe13c7e682a066ed7c1a6f8d75e81378b47b` |
| `kevy-map-7.0.0/src/map_keyed.rs` | `1e0a8593b6b232b075ddb2fb6f9ef99a00b21ba2970fc2edd7abeed10b537c97` |
| `kevy-map-7.0.0/src/grow.rs` | `c334838759deb4cd3f8d9445b38d5a16a3532087de937387a9dc6c86b00b499a` |
| `kevy-bytes-7.0.0/src/traits.rs` | `f66cb0dc25faace5a38b7fab4fb702e6ff5aa477be17d293bfd48ce50bac30c7` |

这些 crate 的 VCS ref 均为 `e756b61f68c90f889757914eed4ebe608e1ea0dd`。其中 `kevy-hash-7.0.0.crate` 的锁定 checksum 为 `2b5b7e95bc81e12bbff9582e9803f1e22d9587c62576232f1b697f401955a64a`。

项目根为 `/workspace/scratch/2448435ef605/nazo-state/`。以下当前文件 SHA 仍与 [BUILD.json](BUILD.json) 的编译前、编译后输入相同：

| 项目相对文件 | SHA-256 |
|---|---|
| `src/store.rs` | `9175e0261afa266f3a7d98a0f0a416542666a0960237c026b4532b652a8eb3c8` |
| `research/capacity-round8/f7_store.rs` | `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` |
| `research/capacity-round8/bench/src/main.rs` | `787196208239b493f706db1114d6aa37499c2bc209140d298c816662bb9590d3` |

## 最短调用链及源码摘录

Nazo：`bench/src/main.rs:19` 配置 `BuildHasherDefault<kevy_hash::FxHasher>`；byte adapter 在同文件第152行以 byte slice 调用 `Store::read`。`src/store.rs:233,244` 的普通读取经 `prepare_read` 调用：

```rust
let hash = self.hash_builder.hash_one(key);
```

`kevy-hash/src/lib.rs:262` 的 `FxHasher` 使用单个累计状态；`write` 的8B循环摘录如下，`finish` 返回 `fmix64(self.0)`：

```rust
let mut state = self.0;
while bytes.len() >= 8 {
    let word = u64::from_le_bytes(bytes[..8].try_into().expect("the len >= 8 loop guard"));
    state = mix(state, word);
    bytes = &bytes[8..];
}
```

Kevy：`kevy-embedded/src/shard.rs:38` 在多 shard 时使用 `key.kevy_hash()` 路由，单 shard 跳过此步。随后 `kevy-map/src/map_keyed.rs:313` 的 borrowed lookup 再调用 `key.kevy_hash()`。`kevy-hash/src/lib.rs:401` 的实际 byte-slice 实现是：

```rust
impl KevyHash for [u8] {
    // 文档注释省略。
    #[inline]
    fn kevy_hash(&self) -> u64 {
        hash_bytes_pipelined(self)
    }
}
```

同文件第121行开始的 `hash_bytes_pipelined` 保留 `s0`、`s1` 两个状态，较长字节串循环以 `multiply_mix` 混合并交替状态，末尾混合长度后调用 `fmix64`。第408行的说明也直接指出结果与 legacy `FxHasher` absorb 路径不同。两者共有最后的 `fmix64`，不能据此认定整个算法相同。

Resident key 同样使用 Kevy 的 byte 实现：`kevy-bytes/src/traits.rs:52` 的 `SmallBytes::kevy_hash` 转发到 `self.as_slice().kevy_hash()`；`kevy-map/src/grow.rs:59` 在迁移时重新调用 `k.kevy_hash()`。Nazo 扩缩容读取保存的 `entry.hash`，不重新调用用户哈希。

## 冻结证据与归因边界

冻结 harness 在 `bench/src/main.rs:435` 将 JSONL 的 `start.hash` 写为 `trusted-key kevy-hash FxHasher; production default unchanged`。这是 harness 的简化标签，只准确描述了 Nazo 选择的 hasher，不能证明 Kevy 的 byte 查询也执行 FxHasher。**原 raw、标签、harness、PLAN、编译输入及 ELF 全部原样保留**；本更正随报告解释该标签，不回写旧证据。

- 不能将跨产品比率称为“相同哈希算法下的表结构比较”，也不能把差异全部归给 Inline SwissTable、Resident Hash、一次/两次 hash、缓存命中或某条地址依赖。不同混合算法及其输出还可能改变 shard/桶分布；本次未量化其独立时间贡献。
- 完整公共 byte 产品对照仍有明确意义：相同字节输入、计费复制、相同24B借用消费、阶段边界全量 oracle、同步逐 key 删除及相同 shard 数均保留。哈希算法和内部路由属于这两个实际配置的完整产品成本；它不是哈希单因素实验。此前“同算法”的解释必须撤回，而不是据此替换竞品原生实现或更换采集计划。
- Nazo F7/Q8 内部对照以及同一 Q8 retain/shrink 对照的 hasher 配置相同；这项跨产品合同更正不改变它们的源码控制变量。硬件共享、采集恢复及未归档尝试的不确定性仍按各自审查记录保留。

本更正不声称 pipelined 路径实际更快、不引述第三方注释中的性能数字，也不将其说明变成新的 benchmark 结果。
