# Metadata 私有主体符号来源补记

冻结报告不变。本次读取主控新定位的两份小型原始符号输出，实际确认父本 `Cache::note_metadata` 为 `0x2811` = **10,257 B**，候选 `Cache::note_document_metadata` 为 `0x424f` = **16,975 B**，此符号增大 **6,718 B**。

该目录只有两份 symbols.txt，没有独立 nm 执行回执；文本本身不含 ELF SHA。对应当前 metadata normal 对照的归属由主控指出，正文/源身份仍引用既有 normal artifact 审计，本次没有重新读 ELF 或执行 nm。它补足了旧报告冻结时尚未定位的小型符号来源，不把静态字节差当作执行周期、整库体积增量或性能回退原因，也不宣称活跃 Search 性能已经测过。

- [parent.symbols.txt](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-machine-code/parent.symbols.txt)
- [native.symbols.txt](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-machine-code/native.symbols.txt)
- [结构化补记及 SHA](sandbox:/workspace/scratch/9b095fa4a08b/native-search-metadata-shell-r2-ordinary-report/code-size-source-addendum.json)
