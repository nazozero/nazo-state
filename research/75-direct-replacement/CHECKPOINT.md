# #75 检查点

- 生产基线 af3f425c13d345e168eddb91dec60ee53baee237。Rust 1.100.0 (0ef1bc386059596dada8fb65b50425aab2ea637a)，Edition 2024。依赖解析继承基线 acceptance/Cargo.lock，两 Rust 后端同 ELF 与 release 配置。官方独立服务源码树，Redis be27259ef075808cd67dc84f89ef1cc4f6f85019、Valkey 8c2c66205ac30e6ae7beb012276d1a4c89b6a0fc，make -j4 BUILD_TLS=no，默认 jemalloc。Kevy Embedded crate SHA-256 577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4。源码身份见 [SOURCE](SOURCE.md)。
- 新归档 208 个 TCP/嵌入式测量进程、32 个运行时开关测量进程；每个无错误并通过 8,192 键终态 oracle。另有 4 个冒烟进程及 240 条 F 条件观察。证据只保留紧凑逐轮、环境、构建身份和源码。#71 客户端 ELF 在两站原样使用，站间 ELF 不同，每站所有配对固定同一客户端 ELF。重新链接时 ELF 可随环境/调试路径改变。
- **确认的可删除工作**是 Pipeline 每命令发送。下一候选限定在独立协议前端：以已有完整请求作发送边界、有界输出、保留回复顺序，在有慢消费者的开放负载中检查积压和资源。第一台受控 Pipeline 增益对单请求不外推，服务开放容量待测。
- **反例保留**。F 的独立面板显示短请求降级在删除通用包装后仍存在。相同表预读明显降低 Nazo CPU，仍有跨引擎差异。小负载缺乏改哈希或表的证据。GETDEL 保留全程释放成本。复合类型和 HA 按真实接入合同进入验收。持久化维护沿用 #49/#74 成果。
- 归档仅含研究代码。结论范围为当前夹具的 TCP 分析和受控合并。生产仍用 af3f425 参照。

