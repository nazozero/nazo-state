# External completed-build and environment review

This is an independent follow-up to the frozen local 63/78/144 review. No external tree was changed, no external executable was run, and no result was pooled.

## Isolation

External and local records report the same uname (including nodename `a09dc885aa74` and kernel `6.18.64`), 10,206,444 KiB MemTotal, ext4 `/dev/vdb` mounted at `/workspace`, numeric service CPU mask 0–3 and client mask 8, and 256 shards. The external historical records contain no boot ID, namespace identity, cgroup/cpuset mapping or physical CPU topology. A present local fingerprint cannot fill that missing historical evidence. Shared physical contention is therefore unresolved; equal reported platform fields are not proof of isolation or proof of causation.

The external `baseline-e4-serial2` build is complete, exit0, and spans 1796955258.2892067 to approximately 1796956923.052462 (end derived from recorded start plus monotonic duration). The local retry78 interval lies wholly inside it, with rustc present in all 8 external resource snapshots sampled during that interval. The local Dispatch144 interval also lies wholly inside it, with rustc present in all 15 corresponding snapshots. Lua smoke48 overlaps as well, but has no performance acceptance claim. The local payload63 finishes before this particular build begins. This does not exclude other unrecorded external activity.

All local measurements and adverse outcomes remain unchanged. Their isolation claim is limited to this session's coordinated agents and compilation. No global-exclusive performance conclusion is established.

## Reuse boundaries

The completed external e4 baseline manifest is `5838c202ab3285225d66b2623e9593c163f138ecd2565812f81caeb76ef3da16`; its default Native, wire, server and Commands binaries all rehash exactly. Its full-union Native manifest is `64f25cff7cbe395b76aa0e806bc808c3d1992c5c641539523dccd1029bbed623`, and that ELF also rehashes exactly. Original driver source, compiler version, release profile and effective environment agree with the local CI contract apart from target/source paths. Eight actual rustc invocations verify core/driver CGU1, service CGU128, O3, debug1 and ThinLTO/linker-plugin-LTO as appropriate.

The actual build source is `e4a40e4b7482520bbe78d6feb6a8da38b26fdd8f`. Comparing that source with audited remote `8b0b615bce72ec95f39d74fc2999b5b6352c09f5` finds only service replication effects changes and their tests under production paths. The root Cargo.toml, Cargo.lock, complete src tree and nazo-linux-io tree have identical Git OIDs. An explicitly e4-built default or full-union Native control can therefore be nominated with this restricted source-equivalence proof; its manifest identity must remain e4. The e4 service/Commands binaries precede the replication-effects unwind repair and cannot stand in for the latest service implementation.

The external e4 Native source is materially different from local d995 fullcore. Reusing it as `core-default` or `core-full` would invalidate the causal comparison. Its legitimate role is a separately named e4/current-Native-scope control, if later approved and measured under an established resource contract.

## Independent external experiments

External payload81 uses the same main/overwrite/payload ELF identities as the local payload63 but has nine workloads, a different randomized sequence, separate storage, timeout120 and maxwal1024. Local payload63 has seven workloads, timeout180 and maxwal2048. Keep the studies separate. The external no-op experiments use source `638dd8550968bd4b9b8fc15605caed693ce5b162`, not local `c892a527`; no candidate equivalence was assumed.

Detailed identities, intervals, build checks and separate-study descriptors are in `external-session-environment-review.json`; actual compile-argument evidence is in `external-session-build-argv-verification.json`. No new timing is authorized by this report.
