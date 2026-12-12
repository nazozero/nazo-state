# Exact main/e08 normal artifact audit

This is a read-only derivative of the actually executed normal auditor at f899cb4b416ed22b11c705ed5e8e4eb3ad5e218a. It checks the two new normal builds from eace671f511089cf43b0ee74cd68e26f827804ea / run 48904456906. It does not build, relink, execute an ELF, run a benchmark, or modify product source.

## Fixed products and normal build

| Role | Exact source | Exact tree | Artifact | ZIP bytes |
| --- | --- | --- | --- | ---: |
| main | 6b95449d493b72690265a5ec23ec0c7dcad1bf8e | 6892a9461443f7a5b9253d6e0a927e259284e4df | 16585576311 | 9,541,820 |
| e08 | e08ec3a4984c6d04eddd08bce13f3b87a95b2f20 | 882c9214b327023a414b7ddd898910a3977a2c79 | 16586033590 | 200,721,460 |

The ZIP hashes, exact CI helper and its complete sixteen published producer-source pins are fixed in pins.json. The fourteen normal builder sources are independently tied to the producer's source_hashes. Both roles retain checked-in O3, CGU1, ThinLTO and debug1, with no profile override or CPU specialization. The ordinary driver is the original 19,037-byte source with SHA256 3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6.

The source author retrieved the live run status and both artifact metadata records and matched all sixteen published helper source bodies. That is not a product-body audit: the first actual ZIP/tar/ELF audit is performed only when the root runs this workflow.

## Different real roles, without feature normalization

Main's actual Native feature closure is default, fixed-clock and persistence; its service feature list is empty. Main has no Commands API and no service build.rs target. The normal artifact therefore contains server, control-native-driver and control-wire-driver: three ELF bodies, two original-driver links and seven successful stages.

E08 retains the full ten service feature markers and the full nine Native markers from the normal service union. It retains all service build-script/library/binary targets, five driver links, six ELF bodies and ten successful stages. Its additional Commands/Request/Lua driver outputs remain real build outputs; they are not projected onto main.

The report validates each role's complete actual Cargo artifact multiset, target paths, features, profiles and local freshness against its exact source contract. It reports the actual relationship between the closures and explicitly does not require equality. It requires the same original normal source-directory spelling across the two roles. No feature is removed to obtain a comparison.

## Reused integrity and producer checks

The downloader is the exact previously reviewed 7,944-byte helper. API metadata and overall workflow success must match the fixed identity. Authentication is used only for the GitHub API; signed storage requests receive no credential. The ZIP byte length and SHA256 are fixed before any nested interpretation.

The archive reader preserves the old streaming implementation. The sole roster change is an explicit choice between the known three-body main set and six-body e08 set. No other ELF is accepted. It reads every ZIP member to EOF with CRC/SHA, every gzip trailer and tar body, the original inventory, trailing zero padding, safe regular paths and the existing size limits. ELF bodies are hashed without being materialized or executed. Only raw small records are written.

The audit preserves the exact original CI completion/quiescence gates, raw normal Cargo stdout classification, metadata-selected local preclean, complete local fresh producer list, dependency variant multiplicity, captured rlib/so identity set and exact direct-link arguments. The actual three first-party rustc invocations must have O3/CGU1/debug1 and the original ThinLTO/bitcode contract. Their feature cfg values are checked using the exact function from the new producer build.py, including rejection of duplicate or unexpected feature markers.

The full role-specific feature comparison is the new producer common.py function with only an explicit contract parameter at its call boundary. The audit also compares its reconstructed result with the producer's stored normal_comparison_contract. The exact retained normal-build record must remain the base of the controls-manifest.

## Evidence and limits

Each role retains its original archive, CI, inventory, normal manifest, controls manifest, normal-build and rustc-contract bytes, complete all-member digests and the acquisition receipt. Eight standard small-file byte identities are exposed in the role's records map for subsequent measurement preparation. The new top-level schema is pr158-main-e08-normal-artifact-readonly-audit-r1 and the group is main_e08.

The artifact omits transitive rlib/so bodies. Their before/after hashes and exact link inputs are original producer evidence; this reader does not claim to independently rehash omitted library bodies. All three main and six e08 ELF bodies, all retained raw logs and every other archived body are independently streamed and checked. The source/tree/clean/feature/freshness proofs remain captured build evidence, not a new rebuild or a bit-for-bit reproducibility claim.

A fresh downloaded ZIP may be deleted only after its entire role audit succeeds. The fixed original artifact remains the acquisition source. Failure preserves small partial records and the local ZIP; the workflow does not upload large duplicate ZIPs. It reports errors by phase without serializing credentials or signed storage URLs.

## Fixtures and follow-up

Existing malicious-path, duplicate-member, CRC, gzip-footer, unexpected-ELF, trailing-data, Cargo JSON and compiler-profile counterexamples remain. Two added fixture methods check three-versus-six roster mismatches and exact main/e08 raw feature cfg, using inert bytes and text only. They execute only in the root's read-only workflow; the source author did not run Python or product tests.

The eventual shared ordinary measurement is a separate prospective plan using the unchanged driver on Native, TCP and TCP4. It will bind this actual audit and original normal manifests. This audit does not create timing samples, a throughput claim, or a performance acceptance decision.
