# 会话 C：相邻 RESP framing 机制证据

产品候选 `63b30d939eba0785aacdc25cd98dbc58a2dced35`，共同 oracle `c9b32086124474ee09d6bef354cb697ca807c9c9`。GitHub 发布前本地对象分别为 cc16f2c / d3d13e4；完整 tree 相同，映射见 identity.json，原记录未改写。

这是中断前已经完成的抽取函数实测，续接只审查并归档，没有重跑。双方同样四项 oracle 各 4/4，另有 560 条目录/分配观察，全部原文本源、构建/执行日志、原始结果按字节保存。测试覆盖两协议、null/empty/binary 邻接、所有字节短写切点与有上限的 vectored 接纳。`inherited/source-provenance.json` 是运行前的准备记录，实际执行以 `inherited/extracted/manifest.json` 和八次退出日志为准。

非空全 Some 数组的描述符由 `3n+1` 变为 `2n+2`，n=1保持4段；n>0完整发送仍为两次目录分配。n8请求分配字节592→480；n512为36880→28704。这是请求分配字节，不是RSS/PSS或端到端收益。模拟1024段接纳时，n511父版待复制23120B、候选0B；实际内核行为尚须TCP研究。两个Vec本体仍24+24B，不是最终编译栈帧测量。

生产只修改 send_large_array：payload借用、预检、一次write_vectored和未发送字节归连接所有的合同保留。入口仍只在 Memory、trailing、out为空且回复至少32KiB时使用；Write/Sync是未改路径的控制。宽MGET必须循环复用最多64个distinct keys，不能改变Native读合同。

本目录不含原执行ELF或dependency本体，不是可离线重新运行完整服务的安装包。来源hash、原生成源码和日志可独立核验；发布后的全服务CI与后续TCP实验分别记账。父版固定3207，不能借用PR最新合成树的通过结论。
