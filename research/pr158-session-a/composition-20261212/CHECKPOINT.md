# A composition H2 correctness candidate

- Research candidate only: uncompiled before this publication, not adopted into PR158. No main push/merge/new PR.
- Public base efc426a2f78de50981b067a648032b088471257d; prior local prototype45b4afafa87d0db2413d873fbadceb2615e4408c retained.
- R4 53d5476e0b152e5581ef0699f5bdbab9110ea0a7 production/test lifecycle changes, including F receiver/cluster/fixed-phase; existing sourceCI48973611126 is independent evidence only.
- C D1+D2 9954b5e87efd7d4c49c9ae9db3739bdd2839c909 server execution changes, production differences retained from prior prototype. Existing336-window run48968079945 and PSS_File+960–1348KiB adverse evidence remain independent.
- H2 complete cumulative src delta493ae079→a89952fb1ddbe5251979aca60f5b390388ad8534, exact src6f0fa0b871539d4f67d80412da77d8819231b437. Evidence-only successor8a6f777e/second.md, CI48980758659. H1 TCP regression and H2 main39 throughput/41CPU warning cells retained.
- A common891f29c29b688577e89af75128fa0ad25aaea83b adds the unchanged seven Memory put/recycling/late-replication controls. This imports test-only differences from c721, not Native N production.
- Memory::put remains original H2/c721 single-lock entry. No A Native N, Counter or R5 product candidate is included. Direct None→H2 native_put would add route/hash and an exclusive-lock cycle under default LRU; do not apply that bridge.
- H2 native/store-if and prepared update are the only core mechanism. No old Table::update/replace_one mechanism restored, no duplicate observation/access/usage publication.
- Next: exact combined source CI and semantic review. Only a verified combined tree can enter a fresh actual-default build and main/API comparison; no multiplication or inference from independent gains. R4 independent stock run48983086294 continues on its separate frozen source pair.
