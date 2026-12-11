# Lua hook candidate integration


D11:30评论7618987908请求将f4bedd作为候选。新研究头325fee23d9cb847d3dbde6fa4e94c46c6e29cc12，[run48766764851](https://github.com/nazozero/nazo-state/actions/runs/48766764851)/job149920347603成功；产品仍3207→**f4bedd2cedeb4b932cc24325eb7142fa1a4f3d0d**。ZIP SHA e3eecac34efb9905910442ab48e0c6b2dcf9e9bf52a0f015c29b52046b5f0e64，3,819,534 bytes，843项保留文件逐项核对，6个明确未上传ELF仅核记录身份。

**A7aa可采取的动作：将这项解释器优化作为独立合成候选接入。** 精确三提交历史依次为b98ecabbff206d9a9be02d95e3c9452ff11ab369（共同oracle）、9af479d060f44dec97c16f407e6b9611a5a6ce6e（生产优化）、f4bedd2cedeb4b932cc24325eb7142fa1a4f3d0d（公共错误边界断言修订）。f4末提交自身只有测试/清单修改，单取它不会带入优化；应整体合流这段历史或取3207→f4的最终精确4文件delta。生产仅VM debug.rs的20行与state.rs的一个inline；其余为166行lua_trace_hooks.rs与清单。A合流重建清单并保留7aa现有JSON/F/bootstrap/EngineSource代码，生产无需Selection、borrowed-argument或其他Lua改动。

用新写的独立Python重新计算192cells/413,003项完整直方图、CPU时钟差值、96pairs与全部统计，逐值匹配保存summary。8case×6pairs×2roles的AA和AB分开，每case恰3AB+3BA。实际rustc命令核对O3/off/CGU128与完整能力；各次至少1.5秒、1000样本，单连接RESP2/P1。全部AA中位数通过预声明门，但单对异常保留。

| A/B成对中位数 | 吞吐 | CPU/command | P99 |
|---|---:|---:|---:|
| Embedded FCALL loop | 1.458282 | 0.685735 | 0.681707 |
| TCP FCALL loop | 1.329227 | 0.749457 | 0.754941 |
| Embedded EVAL loop | 1.095166 | 0.913096 | 0.932899 |
| TCP EVAL loop | 1.087158 | 0.918623 | 0.974551 |
| Embedded FCALL calls | 1.010359 | 0.989915 | **1.062579** |
| TCP FCALL calls | 1.002900 | 0.993415 | 0.990415 |
| Embedded GET | **0.999248** | **1.000822** | **1.006408** |
| TCP GET | **0.991490** | **1.009238** | 0.998993 |

四个loop格吞吐与CPU均6/6有利；TCP GET仍4/6吞吐不利、5/6 CPU不利，不能报全路径Pareto。TCP FCALL loop block3比值2.32888、父P993336.587us的异常未剔除。TCP loop测后RSS/PSS中位数1.009463/1.010357；loop各次样本<10000。server逻辑CPU0/1/2、client3，其中2/3共享物理核，不能称物理隔离。ELF记录75,764,968→75,764,888，仅−80 bytes。

静态fast path只在allowhook=true、count启用而line关闭、count>1时，执行旧分支同样的saved_pc与countdown更新并返回；完整事件、sandbox计费、mask变化、重入抑制、yield/resume仍回原路径。原确切产品CI48752824376成功，四个共同hook oracle实际通过；此新增perf不重写原首轮TCP calls尾反面。与bootstrap VM dump改动无文件重叠。合入Lua capability时，这个全Lua专属的lua_trace_hooks.rs目标需要按实际Lua presence编译；dcfbaac树尚无该新增测试文件，不能假定其off门覆盖新目标。


## Composition record

The three product/test files are byte-identical to f4bedd2cedeb4b932cc24325eb7142fa1a4f3d0d. The original three-commit history is retained as the second merge parent. The first parent is A 7aa1006c, preserving the shared EngineSource view, neutral owners, bootstrap, F correctness and ff77 JSON boundary. Only the source manifest required merge resolution.

The paired raw result was independently recomputed before this merge; the recomputation and script are retained here. Original D evidence remains at https://github.com/nazozero/nazo-state/tree/1c07b0a24add04cced785cc606d02c213f0aa8ca/research . Full composed correctness and global performance remain pending. This is candidate integration, not final acceptance.
