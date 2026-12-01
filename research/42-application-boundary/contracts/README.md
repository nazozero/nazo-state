# 无计时的接口合同检查

| 入口 | 本轮执行状态 | 可验证的结果 |
|---|---|---|
| Nazo af3f425，内存公开 transaction | 实际执行通过，Rust 1.100.0、Edition 2024 | 对已存在和缺失键各提交一对重复键，两次均返回 DuplicateKey，回调调用次数均为 0，原键保持值 7、缺失键保持缺失 |
| Redis 8.12.0，原版服务与 CLI | 启动进程已运行，创建私有 Unix 套接字被来宾环境拒绝，EPERM，退出码 1，命令执行 0 条 | 下面的预期由固定命令源码与官方测试支持；本轮没有取得运行时响应 |
| Valkey 9.2.1，原版服务与 CLI | 同一 Unix 套接字限制，退出码 1，命令执行 0 条 | 下列预期同样来自源码及官方测试 |

两个服务各自配置 port 0、临时私有目录、Unix 文件权限 0700、关闭保存及 AOF。原版服务/CLI 的版本、ELF SHA-256 和启动错误已保存于 servers-result.json。Valkey 官方归档的编译产物在版本字符串中显示 sha=00000000:1；发行归档 SHA-256 为 fec5d34ac6f5c7f35cddcaae368734d8a789f1af2f7c29853e790f093d848d71。另逐字节核对了其 t_string.c、db.c、multi.c、version.h、两个上游测试文件与该归档。Nazo 的七个构建输入、编译器、实测输出及测试 ELF 身份分别在 native-inputs.sha256 与 native-result.txt。[版本来源](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/acceptance/versions.json)

给定普通字符串 a=hello、缺失键 absent、列表 l，原版 MGET a absent l a 依输入顺序产生 hello、空、空、hello。上游测试直接覆盖缺失键和非字符串；重复项来自命令逐项循环。对于排队成功的 SET before one、INCR l、SET after two，EXEC 的三项应依次为 OK、运行期 WRONGTYPE、OK，两个 SET 的结果可再读出。上游 MULTI 测试包含成功操作和执行期错误同处一个回复数组的用例。命令未能入队引发的 EXECABORT 另属一种结果。本轮未把这两份上游测试文件记为本机测试通过。[Redis MGET 测试](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/tests/unit/type/string.tcl#L200-L219) · [Valkey MGET 测试](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/tests/unit/type/string.tcl#L225-L244) · [Redis EXEC 测试](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/tests/unit/multi.tcl#L881-L899) · [Valkey EXEC 测试](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/tests/unit/multi.tcl#L1061-L1079)

## 复现

在本目录执行。Nazo 脚本只复制经散列核对的生产输入，在临时目录编译示例，例程断言重复键、回调与终态。两个原版客户端通过各自服务的临时私有 Unix 套接字发命令，保持同一连接完成整个事务；脚本在取得并验证两个引擎的响应后退出 0，私有套接字不可用时输出实际状态并退出 2。两类实验分别持有项目共用的计时互斥锁以避开性能测量。

```sh
bash run_native.sh /path/to/af3f425-checkout
flock /tmp/nazo-state-round5-timing.lock python3 server_contract.py \
    --redis-dir /path/to/redis-8.12.0/src \
    --valkey-dir /path/to/valkey-9.2.1/src
```
