# 复用标准哈希的长度状态

公开 Store::read 和普通写 API 使用每库独立 RandomState。对照只记住首次遇到的一个字节串长度及其写入后的 DefaultHasher 状态，继续读入每个键的全部实际字节。没有存储任何键、键前缀、最终哈希或路由。新 Hash 流和原 BuildHasher 的输出用同一真实随机盐对数组、动态字节、整数、字符串、复合值及空值核对。泛型 Hash 可观察具体 Hasher 类型，不能由这些夹具推断所有自定义实现都对两种 Hasher 的操作完全等价。正式生产仍使用 RandomState。

同一 ELF、六对平衡、无逐笔计时与独立全量计时，216 个进程通过。65,536 键、四调用者、64 B 命中相对原哈希吞吐为 1.047 倍、CPU/op 0.927 倍，P99.9 为 1.014 倍。8,192 键同配置 P99.9 为 1.111 倍。4 KiB 覆盖 P99.9 为 1.135 倍。计时窗口在验证后开始。两种输入均用相同 key 和 payload 生成规则，实际存储照常逐键比较。

沿用父级完整验收输入。在 /eng/final1 准备阶段执行以下命令。历史启动变量 SHARD_LOCK=std 在这个单独 ELF 中只选择长度缓存器，分片锁仍全部为 parking_lot。

~~~sh
python3 prepare.py /eng/final1 /eng/prefixstudy
cd /eng/prefixstudy/bench
CARGO_TARGET_DIR=/eng/prefixstudy/target cargo +1.100.0 build --release --offline --locked --bin acceptance-closed
cp /eng/prefixstudy/target/release/acceptance-closed /eng/prefixstudy/lock-accept
python3 /path/to/research/engine-kevy/hash-prefix/panel.py /eng/prefixstudy /tmp/new-prefix-runs
~~~
