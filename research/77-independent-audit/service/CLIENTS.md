# 两个官方命令行客户端的实际接入

在 V 独立构建的冻结服务 ELF 上，redis-cli 8.12.0 和 valkey-cli 9.2.1 的普通 PING、二进制 SET/GET/GETDEL 和含重复键的 EXISTS 在 Memory 与 Sync 均得到预期回复。客户端取自各自固定的官方源码构建，真实版本、ELF 和输出在 official_clients.json。

两种客户端的批量导入模式 `--pipe` 均在冻结服务上退出 1。输入由三条合法的 RESP2 数组组成（将 counter 写为 7，加 5，读取），事后用新的普通连接读出 12。两个 CLI 在输入结束后自动发送结束用的 ECHO，其前插入一个额外 CRLF。Nazo 要求每条请求以数组开始，回复 `ERR Protocol error: expected multibulk command` 并关闭。相同输入、同一 CLI 各自对固定 Redis 或 Valkey 服务器退出 0，确认 3 个回复，错误 0。具备自行生成规范数组的 pipeline 的客户端仍可按限定合同验收。

影响范围是依赖该额外空行的 CLI 导入工具。导入者若以退出状态判定整批未执行，会对已生效的命令作出错误重试。要求支持这些 CLI 的部署，放行时须对两种工具检查退出 0、零错误、完整回复和最终值。接受当前范围的部署应明确排除这种批量导入模式。

复现使用 official_clients.py，参数依次为冻结服务 ELF、两个 CLI 路径和私有数据父目录。每个实例使用独立临时目录。第一次运行记录的退出 1 单独保留；随后对两种客户端、两种存储模式和各自的官方服务器补齐对照。Redis 版本源码 redis-cli.c 第 9739 行及 Valkey 版本源码 valkey-cli.c 第 9103 行均可核对结束哨兵的字节。
