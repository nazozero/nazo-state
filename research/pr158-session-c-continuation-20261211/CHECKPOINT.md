# Session C checkpoint

Updated: 2026-12-11 15:01:57 UTC. Inherit decisions and immutable evidence; do not reload or repeat completed history.

## Current refs and coordination

- main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; PR158 open/draft head `ff77e624151ad976ce7ef4440fe2a95b3e96c507`, checked14:48UTC.
- A integration `e2bdf516a56862c7798bd9b96a7ad15668a1517a` (comment7624051154); A owns shared architecture, PR/main and integration. C may change private codec/Connection, not pipeline_in/catalog/Lua completion queue/storage.
- Frozen parent `3207c15d75d926846fde6d3e368d4de81a4dca3d`, tree `c91a238e945668baa3a291efc6ee47609bcacc4b`.
- C results `research/pr158-c-network-results-20261211`, published `6d7f5ae020a0b040c88f0b4b07f39333fc856e26`, tree `fbcbdfb9bc9e4b6495820482032fcc80ddd971f8`. Local worktree `nazo-state-c-results`, branch `session-c/resume-20261211`.
- Last other comment F7624421491 at14:57:18Z; C7624188480 reports productCI/RESP3 peak counterexample. Fetch comments incrementally since14:57:18Z and filter IDs. Root alone posts C comments/publishes.

## Completed: preserve and do not repeat

- Original/repeat network evidence archived in9df58fb and ancestors:504repeat rows/252pairs,2,011,192 independentchecks,96durablereopens,three original ZIPs24,378,952B. Tracking SMT-none T0.969064/CPU1.015461/P991.048890 and Write/Sync gate failures prevent general adoption. SmallVec TCP4n9 T0.991097/CPU1.008957/P991.028333;n8AA CPUfails. No general adoption.
- Framing product63b30d939eba0785aacdc25cd98dbc58a2dced35; commonoraclec9b32086124474ee09d6bef354cb697ca807c9c9; productCI48789423828success. Release was ThinLTO plus serviceCGU128 override, not defaultCGU1 (corrects earlier shorthand).
- Framing studya8e41ae905b75113876976094acdb09fd9d3d646/run48791883188 completed_diagnostic_aa.504measured+12functional windows;873,174raw/pair/protocolchecks+12,946source/Cargochecks pass; eachELF101+45+36protocolcases;48durablereopens;no time/sample shortfall.
- Framing HOLD: n340/341 all6/6 local gains(T1.084196/1.088548,serverCPU0.914865/0.912153,P990.933673/0.935730); n511T0.961395all6worse; n512RESP2P991.079486,totalCPU1.037462. ClientCPU n5111.157604,n512R21.218044,R31.203707. n4AA clientCPU0.930133fails. No benchmark-width selection or general adoption.
- Full evidence sibling pr158-session-c-framing-results-20261211, announced7623360034. Original ZIP12,665,152B/SHA2563b378fd6c8e623e2ebaabffbdbb878172633d58927af6645b4798a925ed75ca2 restored exactly from4parts. Fullfeatures/O3; LTOoff/CGU128 from recorded environment, no verbose rustc; noELF bodies. P16closed-loopbatchP99; persistent panels time reads. Scope unchanged.

## Current RESP3 state and next actions

1. Product branch perf/pr158-c-resp3-spans-20261211/head3226f1cd42d45da09893312179d9f5096c01143a/tree34deb721fd539a0c54bb236e97d85bad09725465, directchild3207. Changes onlylib.rs,resp_codec.rs,source-manifest; no earlier candidate mixtures. Encoder records payload ranges, Connection second parse removed, public normalize_request API/no-spans preserved. PRff77codec equalsparent.
2. ProductCI48801582846SUCCESS: correctness150040719410 and release150040718949;2otherjobs skipped. All3newtests actuallypassed. ThinLTO+serviceCGU128; not fullTCP performance. Logs in resp3-artifacts.
3. Mechanism research research/pr158-c-resp3-gate-20261211/head2643ea84c68bef6f5701f03e0e54f509df3a4909/treefea6ebc3dd2aecf6b54f4e590404fead8f0db443. Run48805063131/job150053064474 fully executed completed_counterexample/intentionalexit2: real8-featurecore,26exactmoduletests pass,22cases×2prefixpaths×2arms×3lifetimes=264ledgerrows,sourceguardpass. CoreO0/crossO0/probeO3; nofullservice/O3 or actualrustc-vv proof.
4. 3226HOLD: peak higher28/44paths,equal16,lower0. Allocatorcalls/cumulativerequestedbytes/ready-live unchanged. Largecases: n65/64KiB+2048B,n513/1MiB+16384B,n4096/1MiB+65536B; bothschedules agree. NewspanVec overlapsFrameVec. Requested-layoutbytes are not RSS,allocatorusablebytes,orinternalreallocoverlap. Independent audit5982checks passed; archiveaudit1484checks passed. Actualextended26/42higher;2ordinaryAPIcontrolsare notordinaryTCP. Shortn513steppednotactuallyfragmented; pathsnotstatisticalreplicates.
5. Original gateZIP resp3-artifacts/session-c-resp3-gate-48805063131.zip,231607B,SHA25655b4bed9671db2fce662fb1377d5c6d68adac09061cacdbe0e14fc5ce39bdbbc,160members/CRCverified. Complete evidence siblingpr158-session-c-resp3-results-20261211:207files/5341408B;499284Btar.xz/SHA2565ffb569e80cc5fc19a32382ba80b600b87f0695d197f862863e7208e1c4e1b78;allmembers+4browsingcopiesverified. Preserve negatives.
6. CompanionnormalCI48805062963failed Check frozen source identity:19newresearch/workflowfiles absent fromsource-manifest. C researchpackage metadata mistake, separate fromproductsuccess/completegate. Preservebothlogs. Futurecompletefixmust alsoadd strictmanifestexception to research-onlydiffguard; no blanketresearch exclusion or rerun to eraseexit2.
7. New UNEXECUTED variants resp3-reuse-prep:consume Frame IntoIter via map→Result<Vec<spans>>, safe stdreuse; publicbranchno spans. Shrunkcalls shrink_to_fit aftersuccess; unshrunkis mechanismcontrolonlydue retainedFramecapacity. Need actual Frame/spanlayout,input/outputcap,peak,ready-live,allocatorcalls,fullerror equivalence. Neithercompiled/published. recover_c_state preparingindependenttwo-variantgate; keep3226and264rows immutable.
8. TCPpreparation resp3-study-prep remains UNEXECUTED:24cases/AA6+AB6/3sec/client/1000batches/576windows; ordinary/attribute/streamed/chunked/combo,P1/P16,TCP4,n64/n512,actualchangingWrite/SyncSET. New72cases=60positive+12RESP2negative,386attemptedcommands/204exchanges/4durablereopens. Network101+tracking45 inherited; framing36notrerun. Staticv3passed372checks; originaldraftfailuresretained. Clockplaceholderunfrozen. Executeonly justifiedcandidatewith exactSHA/actualverbosecompilerprofile/semanticgates.

## Resources and publishing

- Root /workspace/scratch/17c12cd5c779; old C worktrees/evidence preserved under8dd9d871cc6a and91118b4d932f.
- Shared heavy.lock continuouslybusy; directfcntlconfirmed. No C localcargo/rustc/probe/perf ran and no lockbypass. IsolatedGitHubrunners used. Disklimited, analyzeZIP withoutlargeextraction. No topologyfixturefallback.
- gitpushlackscredentials: use GitHubcreate_tree/create_commit/update_ref(expected_sha) onlyCbranches; verifylocaltree; fetch exactSHA blob:none; archivelocalidentity before soft-reset only owncleanidenticaltree. Avoidunknownpromisorreads.
- Next: publishthiscompleteaudit/archive+checkpoint; isolatedfrozenreusegate; choose/reject byalllifetimecosts; then fullTCPstudy ifwarranted; coordinateA. Raw evidenceimmutable,checkpointmutable; plans/staticchecksnevercountasexecution.
