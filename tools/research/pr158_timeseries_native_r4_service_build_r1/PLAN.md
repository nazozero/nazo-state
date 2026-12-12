# Native TimeSeries R4: exact bbf integration normal pair

Common: bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68, tree de4ab6a5031ed2db29cc435f156e392ee252e0f1.
Native: 7f9174f0844d6a698fc6c58b8bd3f87925faab09, tree a9b70382c110856c0ccf11795b333fa95caf377a, parent bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68.

The candidate changes exactly the 16 source/test paths in the actual gated integration plus its refreshed source manifest. The 16 file bodies are identical to the full, TimeSeries-only and Lua-only absent-TimeSeries gates: 48 positive tests, three expected native-fence negatives, and 204 real-peer checks. Shared a097 topology/fence, 320c FULLRESYNC admission, and bbf UNPAUSE code is pinned in integration-source-pins.json. No other optimization is stacked. The candidate is a research snapshot and is not an adoption or PR-update claim.

Reuse the reviewed R3 normal builder from commit 0a582217155eb696d943ace41c48bd261ad92996 and actual run 48913788396. Executable helper/workflow changes are fixed commit/tree and helper/role labels only; inverse byte equality is recorded. All original Lua and ordinary drivers, scripts, linking flags, producer validation, ownership cleanup and archive rules are unchanged. No driver or service is executed by this artifact job.

Both independent jobs check out the source under the same spelling, source. Use the checked-in Rust 1.100.0 release O3, CGU1, ThinLTO and debug1 with full default service/core feature unions, jobs1, no profile override or CPU specialization. Require fresh normal local producers, the three actual first-party rustc commands, all five original driver links, and six normal ELF bodies. Capture dependency identities without claiming unarchived transitive rlib bodies were independently rehashed.

Before acceptance, independently audit the actual artifacts, then repeat the latest-source full-service fairness, default multi-reactor and ordinary controls in separately owned experiments. Preserve arrival-to-complete and send-to-complete results separately and retain inconsistent controls. Previous a8d/27a7 measurements do not substitute for this new pair. Root owns publication, CI dispatch and performance execution.
