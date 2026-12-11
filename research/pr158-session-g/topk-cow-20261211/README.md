# PR #158 · 会话 G：TopK 未变桶的 Cow 复制候选

## 当前状态

本检查点所在提交是独立待验候选，直接父为 `6f3e7a0807aafeb78c6c3f14b57a4218d0695649`，父 tree 为 `fa11bf84d1a857e89fd0af390f655de7fd4ccb36`。产品源只增加六行；格式解析与静态差分已检查，**没有编译、执行测试或测量**。根会话发布时必须另行记录精确 commit/tree，并依据该 SHA 的新 CI 和研究证据判定。

本候选不包含 `4540bcad7ca718b87b9b03d1bcb7a20dcf34866f` 的概率端点代码。该候选的 small-collision/matched 与 Sync P99 反例继续成立，不由此候选覆盖。

## 可删除的成本

原 `TopK::decode` 借用桶数组。每行无条件 `set_bucket` 会通过 `Cow::to_mut` 在首次写入时复制整个 `8 * width * depth` 字节数组，即使全部碰撞抽样都失败且桶字节未变。随后原 `Native::sketch_update` 仍会完整编码后像，所以这一临时复制不是编码写回所必需。

本改动仅在原 `else if amount != 0` 碰撞分支保存入行 `(fp,count)`，执行完整原 `powf`/RNG 循环后比较最终二元组。相同时只跳过该行 setter。新比较覆盖所有未改变桶的碰撞，不依赖零概率、特定数值或 benchmark 输入。原 RNG 仍每次推进，heap 后续路径仍执行，原完整 Put、TTL 与 WAL 路径不变。

普通 matched 分支、`amount=0` 行为、浮点表达式和所有原 RNG 调用的源码保持相同。这个源码局部性不保证机器码相同，也不能证明小更新无性能退化。直接持有 owned TopK 时没有整块借用复制可省，必须作为反面控制。

## 正确性证据合同

`src/native/probabilistic/topk/cow_tests/parent_6f3.rs` 保存父版本完整生产 TopK 实现，不含父文件测试模块。测试前导声明和末尾标记之外的生产前缀逐字节相同。其依赖的 hash/Reader/Native 代码也未修改。完整原文件与生产前缀 SHA256、测试源 hash、静态审查时间见 `static-review.json`。

三项原有概率缓存测试原样保留，新增五项测试：

1. 未改变的碰撞在借用和 owned 对象上逐步匹配冻结父完整编码，包含 RNG wrap/连续性；借用状态仅作为实现机制断言，不作为性能证据。
2. `decay=1,count=1,amount=1` 的指纹更换但计数相等反例；最小正 subnormal 概率遇到零 RNG draw 仍成功。
3. 同一调用混合空桶、匹配、未变碰撞和替换，概率表达式边界、count wrap、零增量及后续多 item 流。
4. 实际 Native 的完整存储字节和 TTL；截断/非法表示，以及局部更新后 closure 返回错误时的原子性。
5. Write→Sync→Write→Sync 重开后的完整字节/RNG、TTL 和 WAL；相同后像成功更新仍 Put，非法/失败更新不追加。

这些测试均未运行。建议根会话的精确 SHA 正确性门至少覆盖以下两种功能集合，编译工具链使用 Rust 1.100.0：

```sh
cargo test --locked -p nazo-state --no-default-features --features probabilistic native::probabilistic::topk::
cargo test --locked -p nazo-state --no-default-features --features probabilistic,persistence native::probabilistic::topk::
```

完整功能集与 release 门沿现有 PR 合同执行。当地 1.100.0 安装无 rustfmt，静态格式检查使用 1.100.1 安装中的 rustfmt 1.11.0；不声称已执行 1.100.0 的编译或格式 CI。

## 下一步研究建议

先等待新 SHA 正确性门。后续单独冻结 `6f3 → 本候选`，沿用现有完整功能、Rust 1.100.0 O3/off/debug0/CGU128、相同绝对构建路径和原始 source manifest 门。不能复用 endpoints 的产品补丁或把跨研究比例相乘。

第一阶段以机制和现存反例为限：保留 Native/EmbeddedCommands 的小碰撞与 matched 控制、原 Sync 尾延迟反面，新增宽桶 borrowed 未变碰撞和直接 owned 对象控制。完整 RNG、后像、持久化语义仍由冻结父验证。原成熟 driver 的共同输入应保持原字节身份；新增 owned/宽桶输入用单独明确标识的补充驱动，并保留全部原始数据、直方图、负面和未知格。

比较/寄存器生存期及代码布局可能带来新成本；机制断言只证明省去了某次临时物化。只有同一次研究的真实端到端吞吐、P99、CPU、内存和持久化结果，才能决定是否值得进入完整验收。任何通过均不自动采用；最终集成仍由会话 A。

## 持久化与清单

原 manifest 的 2,415 项全部继承；只更新 `topk.rs` 一项并新增两份测试和两份本检查点文件，最终 2,419 项。未物化的原历史条目没有被丢弃或改写，没有重新归档旧研究包。所有静态操作固定到 CPU 6–8，没有抢占根会话的 heavy.lock 或启动负载。
