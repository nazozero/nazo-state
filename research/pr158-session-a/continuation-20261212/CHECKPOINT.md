# PR158 session A — minimal continuation

Updated 2026-12-12 13:15:25 UTC. Original adverse results and gates remain authoritative. No main push, merge or new PR.

## Current

- main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; PR `efc426a2f78de50981b067a648032b088471257d`, draft/open. 493/efc are docs-only; product=`c7218b734c300c207c6f69959338aad2eb4e9fb3`.
- Already adopted: B9282c53e; E7f65b24e/1395340a; G7ad07880/6f3e7a08; H39017612+3bac4cbd together; Lua9208a473+c7218b73. No new performance candidate adopted in this continuation.
- Latest coordination [7652205403](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7652205403); H response7652038509. Previous detail is retained in checkpoint commit `f58ac9825a6b73bd829e24f819c8c779317656bc`; do not reread/recompute closed evidence without a missing fact.

## Live / next decisions

| Work | Source / evidence | Decision / next action |
| --- | --- | --- |
| Typed/lifecycle/F | R4 `53d5476e0b152e5581ef0699f5bdbab9110ea0a7`; CI48973611126 completed16success/2 original skips, fresh default411/withoutSearch396/withoutReplication210 | Source qualified, performance HOLD. R2/R3 failures retained; R4 test-only repair preserves assertions. |
| First typed stock | Helper `45dbb5197476188a77636692aa47163a4ddcb509`, tree501e656a42801236b1604e5a02fb1aeafea4c794; [run48978302585](https://github.com/nazozero/nazo-state/actions/runs/48978302585), job150644822440, attempt1 | Actual build step in progress. P=c721/N=R4. Freeze default ordinary+D driver ELFs once; do not start duplicate build. Ordinary15 Memory/240max windows only after exact payload review. D12/576+24smoke proposal remains disabled. |
| First Native screen | P891f29c29b688577e89af75128fa0ad25aaea83b/Nb0ed86cabe24c761bcf6df81d4eba8b1385c0b78. Producerf0afb579/run48969211634; original ELF artifact16616246841 | Old machine gate FALSE/6 failures/0 historic timing. Separate limited inline qualification, caller growth retained. No performance adoption. |
| Native execution | Helper `653903035f0c70c890fa31d2758d691bc113b360`, tree5f69c5ddfe34c60449e3645cbfef8cea7fb51779; [run48978409396](https://github.com/nazozero/nazo-state/actions/runs/48978409396), job150645162883, attempt1 | Fixed original payload verified/downloaded; measurement step active. Same18 Memory cases/4AA+4AB/max288/all thresholds. No recompile, repeat or old-gate override. Root REVIEW is committed outside immutable helper inputs. |
| C | D1+D2 `9954b5e87efd7d4c49c9ae9db3739bdd2839c909`; P3cc013ea; controller7ad6e03f/run48968079945/artifact16616274825; checkpoint1b884f14 | Complete336/336,21 gates,both8 oracles. Eligible for composition review only. Embedded PSS_File+960–1348KiB all16pairs retained; TCP4 R2 GET+0.98% near AA is not reliable restoration. C frozen. Reuse `/workspace/scratch/e34dc25a3a1b/d2-results-48968079945/`. |
| H | research/pr158-session-h-embedded-20261212; source tree26e0e00cd3635ef51e025b67a19596384e0cf3a8; comments7651848615/7651995772 | Env655 exclusive. Core263/workspace863 passed. First default6-round study: Native improves but TCP16 SET throughput−6.1%/CPU+6.5% (6/6), TCP4 SET CPU+5.6%. HOLD; H continues core-side diagnosis. No H successor included. |
| A composition | Local `45b4afafa87d0db2413d873fbadceb2615e4408c`, treead6e73efe18cc7fb3fd82157db1d328d7fa3a0f7; branch research/pr158-a-composition-20261212 | efc+R4 crates+C D1/D2. Uncompiled/unpublished/unadopted. Static review preserves all R4/H/parser/Task logic; lib differs from C only by R4 module declarations. No independent-gain arithmetic. |
| R5 | commoncfe006ca/candidateae5e451f, both c721-based | Owner/product gate unconfirmed. Overlaps runtime/Task/affinity/shutdown; detach/retry/affinity fallback differ from A real-join policy. Do not import whole candidate. |

## Closed / held — do not rerun

- Counter c776ac89→b01b52aa/controller63e56b4c, run48949984427/artifact16607722606:126/126, originalgate6 FOLLOWUP_ELIGIBLE, not adopted. No ELF retained; cold alignment/INFO/reset/tail/current composition unproved.
- C P5/S3be30233c rejected. Native Singleton0140→3213 (378), Bridge1e41→5ae8 (297), metadata2205→f51e (378), EVALSHA d356→eadf (144) retain adverse evidence and are not independently adopted. Existing9b reports; no replay.
- D89cdb8b3 old54case HOLD is not typed evidence. F receivera8ca130d/clusterb3059185/fixedphase9e7f18eb are individually qualified and joined in R4; privateWeak/backlog HOLD. G81133709 TS0a457b40 hotP99 failed; packed/Cow/TWA/capacity HOLD, cold stopped. E cosine5699fc94 HOLD.

## Execution / final acceptance

- Native small audit already read once: `native-stock-48969211634/audit-original`, qualification.json SHA75fb82931742c8625beb91e0724a83af1f61a3037afc5907da48e036d60cd532. Do not download/reconstruct again. Original full ELF is consumed only in the current CI.
- Both helpers passed independent ownership review; pending-only cancellation, retained leader, scoped own-PG reap. Old owned/framework files unchanged. Real7 fault scenes+normal controls passed; failed r1 preserved. Details/pins in each immutable helper checkpoint and Native REVIEW. Native input digest356f6667165620bd2dc419b9f6b046e8a0551789a3d066aa5d502f4b5c0a89e2.
- Existing heavy lock `/workspace/scratch/nazo-state-pr158-heavy.lock`, inode265119. A local heavy work exited; H owns655. Default build/measurement use separate CI jobs. Never replace lock or retry local stock SIGKILL with a disguised profile.
- Final main comparison: d8df4941 Native/TCP, each version's actual default features. Main lacks Commands/Request; API_BASE3207 separate. Candidate reusable main ELF artifact16550829399 (run48827667082; digestd9477f2337cad9da34e9f1e8c51391ade99924fcfb25aa9d99e203282f74c805) and API artifact16552380400 are not yet consumed/qualified. Verify exact baseline manifest/ELF/source/profile on first consumption. Original panels/alerts are reusable, never automatic adoption; MGET/TTL/key shapes/first-use coverage stays explicit.
- Next: interpret both first studies, complete current-source demand qualification, receive H's valid frozen leaf, then qualify exact composition and default main-to-PR Native/TCP/compatible API throughput/P99/CPU/memory plus semantic/durability gates. No global acceptance reached.
