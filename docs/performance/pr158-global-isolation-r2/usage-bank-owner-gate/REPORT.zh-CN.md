# Bank-owner R2 ordinary48：实际原始证据审计

**run48982632053 的四次布局和44次其他普通测试由实际stdout核验通过。三个原ZIP、299个成员的正文/CRC及四个完整ELF正文均已实际读取，源/编译器/feature/profile/fresh与owned清理合同也通过。** 这只完成两core libtest配置的48普通子集，不是完整正确性、持久化或性能验收，不能据此采用R2。

## 来源与真实读取

helper22436436df31c5df81404b09c56be398451fe263，tree369d09bc3a4f248f2d1b98a7d4106c883e6bae38，soleparent5c5f。本地实际Git header和五份冻结helper正文已再次核对，无需fetch。run/API和三个job均success；本报告的通过结论另由实际内容导出。

读取器使用root已审source-index b51e35cf…版本。先完整核每个原ZIP API size/SHA，逐member重算正文size/SHA/CRC；只读ZIP适配器重放实际冻结verifier，另按行独立解析精确测试名/status/libtest总结。四gzip继续流式解压至EOF，核真实ELF magic/bytes/SHA与fresh Cargo executable相同。未落裸ELF或重复gzip/tar，也未重跑compiler或产品。部分校验逻辑复用原verifier，不冒称另一套完全独立语义oracle。

## 源与编译合同

四个实际checkout HEAD都是5c5fc64819cfcbcec74200dd003ffad7c47ffb64。common没有patch，实际tree38702aa0be65922c199dbd90cde61d9212fe6d4c；candidate应用冻结production.patch后实际treec7cc620ab40e973023e3eaa8f85b0d22f17adb37，与源叶2885836吻合。不能描述成直接checkout2885836。各次完整manifest2730条，layout前后及ordinary后源状态、staged diff和所有变更blob/pin一致。

四臂真实rustc -Vv：1.100.0，commit0ef1bc386059596dada8fb65b50425aab2ea637a，LLVM23.1.5；Cargo1.100.0，commit3acc79c0c841844675bc53a605922dbfc441e750；host x86_64-unknown-linux-gnu。实际verbose stdout和同配置两臂版本逐字段比较一致。

实际root profile为opt_level0、debuginfo0、debug_assertions=true、overflow_checks=true、test=true。full_core为11个显式core features：fixed-clock,json,key-watch,persistence,postcard-codec,probabilistic,replication,search,sharded-bytes,timeseries,vector；reduced仅去search/key-watch，其余9项保留。这不是默认全server O3闭包。

每个full臂135个fresh Cargo producer、3个fresh first-party；每个reduced臂97/3，合计464个Cargo记录。common每臂33个实际命令、candidate35个，合计136，全部原始退出/等待与fresh源和独立target通过。两角色各自空的新target，source/target不共享，同配置锁文件、编译器、profile、features、完整规范化依赖合同完全一致。

## 四次真实布局

| 项目（B，align项是对齐） | full R1 common | full R2 candidate | reduced R1 common | reduced R2 candidate |
|---|---:|---:|---:|---:|
| compact | 120 | 120 | 120 | 120 |
| deadlines | 48 | 48 | 48 | 48 |
| exclusive_guard | 48 | 48 | 48 | 48 |
| read_guard | 8 | 8 | 8 | 8 |
| rows_heap | 56 | 56 | 56 | 56 |
| rows_packed | 56 | 56 | 56 | 56 |
| shard | 512 | 512 | 448 | 448 |
| short_bank | 48 | 64 | 48 | 64 |
| store | 240 | 240 | 168 | 168 |
| table | 320 | 320 | 256 | 256 |
| table_align | 64 | 64 | 64 | 64 |
| table_lock | 448 | 448 | 384 | 384 |
| wide_bank | 48 | 64 | 48 | 64 |
| width | 56 | 72 | 56 | 72 |
| write_guard | 48 | 48 | 48 | 48 |

三项私有增长是前瞻固定预期而非任意允许：Width56→72、两个Bank48→64。完整growth字段真实保留，**两配置no_growth=false**；另十二个outer/guard字段无增长。每个配置完成两臂layout比较后才开始普通阶段；两个CI job之间没有声称全局屏障。

共同普通阶段ACCOUNTING_LAYOUT也一致：full一shard828B/1024shard524604B，reduced692B/458996B。对R2 Compact120B、Table320/256B和guard48B是本次实际尺寸；这些尺寸不推导性能收益。

## 实际精确测试名

下列每个名称在common/candidate × full/reduced各执行一次并ok；layout阶段每臂1，ordinary阶段每臂11，共48。实际总结均无failed/ignored/measured，filtered-out项目未计入。

- `byte_memory::table::memory_tests::component_accounting_records_physical_and_guard_layout`
- `byte_memory::table::compact::physical_deadline_owners_follow_normal_repack_and_reclaim`
- `byte_memory::table::compact::physical_owners_follow_every_compact_width_and_access_transition`
- `byte_memory::table::memory_tests::access_words_survive_rehash_layout_moves_and_respect_lrm_and_no_touch`
- `byte_memory::table::memory_tests::deferred_purge_runs_after_transaction_guards_and_sampling_keeps_metadata`
- `byte_memory::table::memory_tests::owned_capacity_and_payload_follow_layouts_growth_expiry_and_reclaim`
- `byte_memory::table::memory_tests::publication_accounting_records_and_bounds_owner_layout`
- `byte_memory::table::memory_tests::shared_totals_follow_explicit_guard_publication_and_peak_order`
- `byte_memory::table::memory_tests::stable_writes_keep_and_nx_conditions_preserve_owned_bytes_and_peak`
- `byte_memory::table::memory_tests::successful_restore_keeps_physical_owners_and_publication_exact`
- `byte_memory::table::memory_tests::whole_table_swap_keeps_contributions_with_distinct_publication_owners`
- `byte_memory::table::memory_tests::whole_table_take_and_replace_publish_the_owner_contribution`

## 四个真实ELF正文

| 构建 | bytes | SHA256 |
|---|---:|---|
| common-full_core | 95255120 | `8c324a4392bc896e61eb1d760e4540a04f78a96c230db6aa4294ce28033e9e04` |
| candidate-full_core | 95253968 | `6d621a55806136fff61e5b65185c211341a25a9f7fe0a136f1102c4daf71bfaa` |
| common-minus_search_watch | 48249968 | `0d4e4eacae01e6ad146e49395efde6c43500bb45d0266f69dc4ab77cab21efa5` |
| candidate-minus_search_watch | 48248744 | `10f0fdfc852fcd06595e12c415a83f9fb119d23701b1002d076da4f1d32603be` |

这些是实际正文读取，不依赖文件名或CI summary hash。common两ELF与先前R1 candidate接受记录相同，且本次仍有独立target/fresh=false的实际Cargo证据，不能据相同SHA误称缓存复用。没有从ELF体积推断性能。

## 所有权、失败保留与空间

full owner2721、reduced owner2697均exit0、waited=true、quiescent=true；无timeout/interruption/signals。target cleanup均owned/removed/after_quiescence=true。safe upload实际manifest覆盖所有retained原始文件，原ZIP名单与每项hash相同。原stdout/stderr和完整producer记录保留在ZIP；所需小stdout及pair/execution另外保存。

本地下载session53910、审计session8846均已collected exit0。所有ZIP/ELF流已关闭，无active下载、编译或产品。原ZIP78,320,335B，审计核心完成79,188,257B；最终含小报告/索引的精确目录量另见completion-summary.json，低于128MiB硬上限。signed URL仅0600私有规格文件，不进入报告或源索引正文。

本次未遇到需隐藏的原始失败或跳过项目；不把其他run的成功/失败归入这里。原7357参考、R1普通378与resident54不利格子全部保留。此48对子集没有增加SharedSlot、without-persistence、overflow等新执行证据；既存全CI不删改，停止的异常复现不重做。normal helper仍待root读此actual证据后决定发布；正常全服务O3及四表面、增长/churn、活跃能力/持久化和最新head最终复核仍待完成。
