# 64 B Value 从写入到跨线程释放的地址追踪

此前探针在预载结束后才开始追踪。本探针只补充写入前的分配归属和从生产线程至最终释放线程的地址链。Nazo-State 源码为 af3f425c13d345e168eddb91dec60ee53baee237，官方 kevy-embedded 7.0.0 使用 8bf23dce 的 allocprobe 锁文件和 feature 设置。系统为 x86_64 Linux、glibc 2.41，Rust 1.100.0（0ef1bc386），Edition 2024。Rust System 承担实际分配，外层线程局部钩子使用定长栈内事件记录。

同一生产线程循环重用一个 64 B 输入 Vec，按 #71 的 16 B 键、版本字节与末字节规则填值。Nazo 调用者在公开 insert 前执行 to_vec；Kevy 公开 SET 接收借用切片。两个引擎各使用 256 分片、默认哈希和无 TTL 值；Kevy 使用手动过期检查配置。每个进程只执行一种引擎，地址布局只反映该次运行。它适合判定同一存活缓冲区在各阶段的虚拟地址和所有权流向，无法据此推算任一引擎的 CPU 开销或分配器相对表现。

每次写入后通过公开借用接口记录驻留首地址，与该键的写入阶段分配事件按地址、请求长度 64 B 匹配。四个另外创建的线程按连续且互异的键区间消费。逐键复验驻留、返回和同线程析构时调用 System.dealloc 的地址及长度一致，比较全部内容，再验证删除后未命中。移除窗口允许出现其他指针的分配事件。历史单线程探针的 0 次分配不能外推为任意竞争条件下所有运行时都不分配。每个引擎的三组收据使用相同 ELF 的三个独立进程，避免另一个引擎先分配和清理所带来的状态继承。

write_alloc_all、write_free_all 和 write_realloc_all 只数公开写调用期间本线程上全部 Rust 全局分配器调用。Nazo 应用的 to_vec 位于其前；Kevy 的载荷分配包含在 SET 内。表增长等活动也会进入计数，哈希随机种子和表状态会改变绝对值。表内记录与键的驻留、分片同步和分配器内部工作均不等于一个 64 B 载荷分配。计数器不涵盖 C 库中绕开 Rust 全局分配器的活动、分配器页归还内核、物理页、arena 所属、NUMA 或硬件缓存事件。

全部消费结束后，以预先保存的地址整数计算载荷首字节所在的不同 64 B 虚拟地址块及 4096 B 虚拟页，另计同一块或页包含两个以上消费者区间首地址的数量。此处不读取已释放内存，不含载荷尾部及分配器元数据；相邻区间共用虚拟页也不证明它们同时访问相同物理 cache line。记录不含任何原始虚拟地址。

此程序在离散阶段启用跟踪，额外借读和后续状态核验会影响调度、缓存与运行时间。它没有可采纳的吞吐、CPU/op、RSS/PSS 或尾延迟结论，不作性能试验。六个进程的数值见 receipt.csv；数组容量溢出、字节不符或释放地址不符均会中止程序。

从含两个固定提交的 Git 工作树运行。将 HERE 指向此说明和 main.rs 的目录。这些步骤在临时目录中构建，仓库工作树不作更改。依赖已在本机离线缓存，首次获取依赖可先运行 cargo fetch --locked。

```sh
HERE=$(pwd)
tmp=$(mktemp -d)
git archive af3f425c13d345e168eddb91dec60ee53baee237 | tar -x -C "$tmp"
probe="$tmp/docs/research/getdel-ownership/allocprobe"
mkdir -p "$probe/src"
for file in Cargo.toml Cargo.lock; do
    git show "8bf23dce05818414c1fd8589d76525ddf3e9a21b:docs/research/getdel-ownership/allocprobe/$file" > "$probe/$file"
done
cp "$HERE/main.rs" "$probe/src/main.rs"
CARGO_PROFILE_RELEASE_DEBUG=0 cargo +1.100.0 build --manifest-path "$probe/Cargo.toml" --release --locked --offline --target-dir "$tmp/target"
for engine in nazo kevy kevy nazo nazo kevy; do
    "$tmp/target/release/getdel-ownership-probe" "$engine"
done
```
