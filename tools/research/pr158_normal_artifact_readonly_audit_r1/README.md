# Fixed normal-service artifact audit — source r1

This is a new, read-only audit helper. It is not a reconstruction of the lost local
root checker or of its old acquisition/review output. It runs no Cargo command,
compiler, ELF, service, driver, benchmark, or performance analyzer.

## Fixed inputs

| Group | Build run | Helper commit | Product roles |
| --- | --- | --- | --- |
| zero | 48886256527 | 5b4afb358b394deaa8f6109aa6690a7026f46c91 | parent / zero |
| lua_body | 48889840222 | 27e5f37d4d0e51001d1cefe89327ddce89d7a216 | parent / body |
| memory_route | 48893958068 | 4d5d16a23fc546c7144bd62f7a56810af503cbe4 | parent / route |

pins.json fixes every source/tree, helper/source identity, artifact ID/name/run,
complete outer ZIP length and SHA256. Zero additionally retains its independently
preserved historical tar/manifest/controls digests. Lua and Memory tar/manifests
are bound by their complete fixed outer ZIP identity, then checked against their
actual inventory/CI/companion records; they are not assigned guessed historical
digests. Every role is audited anew.

Memory's parent already contains Zero R4 and the common route oracles. The three
pairs are separate source comparisons; this audit is neither a PR-wide result nor
a new claim that e08 is the current PR head.

## Reused and new code

contracts.py preserves nine named pure functions exactly from the public normal
importer/builder. comparison_contract has only an explicit contract parameter
added; its feature/profile/source logic and variant multiplicity are unchanged.
release_contract substitutes the fixed per-group builder identity for the old
single-builder constant. source-proof.json records exact source spans, digests,
reverse-equality checks, all public helper blob identities and the six product
Git trees.

Primary references:

- e6e3781c49d433de8d5238ec592ab940ea445cce:
  tools/research/pr158_admission_ci_measure_r1/artifact_import.py
- 27e5f37d4d0e51001d1cefe89327ddce89d7a216:
  tools/research/pr158_lua_compiled_body_r2_service_build_r1/{build,common}.py
- 905f2153c81cb8805ae58dbcf5e0199d6eb5c3f0:
  tools/research/pr158_readonly_panel_review_r1/download.py
  (exact blob 4749da9a05b3ed47d650b9c0f13693b5806d03f1)

download.py is retained verbatim. Its definitions are imported after a SHA check;
its main is never called. Its original 128 MiB per-member extraction limit would
reject the approximately 200 MB normal tar member. audit.py therefore reuses its
authenticated, nonredirecting API getter and explicitly unauthenticated signed
storage request pattern, while stream_archive.py reads the nested archive without
writing a tar or ELF body to disk. No credential or signed storage URL is retained.

The new reader checks the complete fixed ZIP SHA and byte length, every ZIP
member CRC/SHA and safe three-file roster, gzip CRC/ISIZE to EOF, safe regular
logical tar members, every file body SHA/size, duplicate/link/traversal/sparse
rejection, the original complete inventory, and zero padding after tar EOF.
PAX metadata is parsed by the standard tar reader and covered by the complete
compressed member SHA and gzip/ZIP checks. Six exact ELF bodies are read completely,
checked against both original manifests and inventory, and never materialized.
Only small original evidence is written. The explicit budgets are 512 MiB outer
ZIP, 3 GiB streaming expanded extent, 1 GiB per tar file, and 256 MiB total small
evidence (64 MiB per small file); a budget failure stays a failure.

## Normal-build acceptance

A successful role requires all of the following:

1. Live API run/artifact metadata matches the exact successful fixed run and helper.
2. Inner and outer CI bytes match; original source/tree, wrapper/helper hashes,
   Ubuntu 24.04/glibc 2.39, compiler commit and original completion agree.
3. The complete raw normal Cargo stream parses strictly. Identified -vv
   "[crate semver] cargo:..." forwarding is retained and separately counted;
   arbitrary non-JSON text, duplicate JSON keys and nonfinite values are rejected.
4. Actual normal artifacts have the exact full service/Native feature rosters.
   No test artifact is accepted. Metadata and recorded preclean select all local
   producers, and every actual local producer is fresh=false. Cached registry
   dependencies remain allowed; no wholly empty-cache claim is made.
5. Raw -vv output contains exactly the original three first-party rustc invocations:
   Native lib, service lib, service bin. O3, CGU1, debug1, ThinLTO/rlib link-time
   bitcode, no CPU specialization, unwind and release-check contracts are checked
   by the original pure parser. The checked-in release dict is unchanged.
6. Ten original build/link stages succeeded and were reaped. Their raw logs,
   actual argv, process-group absence receipts and top-level quiescence match.
7. The five direct driver links use the exact frozen source paths and normal
   rlibs, O3/CGU1/ThinLTO/debug1 flags and original cfg/extern arguments. All six
   archived executable bodies match the original normal/control manifests.
8. The pair's complete normalized normal artifact closure, including duplicate
   dependency variants, is equal. Cross-role ELF equality is reported separately;
   Native equality is never presumed or required.

The unarchived dependency rlib/.so bodies cannot be rehashed here. Their original
before/after identity records and exact link argv are cross-checked, not presented
as newly materialized dependency bodies. Likewise, this is source/build-record
and archived-body consistency, not a rebuild, reproducibility, loader, correctness
test, performance, or global-acceptance claim.

## Invocation for root after source review

The Python interpreter is the only process required. No shell/compiler/product
is invoked by these sources. ARTIFACT_READ_TOKEN is supplied by the authorized
read-only CI environment; do not put it in an argument or log.

    python3 fixtures.py
    python3 audit.py --group zero --output /new/zero-audit
    python3 audit.py --group lua_body --group memory_route --output /new/other-audit

Omit --group to request all three pairs. --zip-root may provide fixed existing
GROUP-ROLE.zip files; live metadata and all body checks still run, and existing
files are never removed. Without --zip-root, each fresh download is retained on
failure. After a successful role it is removed unless --retain-zip is supplied.
All original artifacts remain bound by API ID, expiry, length and SHA. No
permission escalation, alternate event, feature change or fallback build exists.

## Output binding for the 1377 importer preparation

Top-level review.json uses schema pr158-normal-service-artifact-readonly-audit-r1.
complete applies only to selected_groups. Each groups.G has complete,
equal_normal_feature_closure, cross_role_elf_equal and roles. A group fails if
either role fails or its full normal closure differs.

Each successful role has:

- directory: canonical relative G/ROLE.
- source, tree, harness, run_id, artifact_id, name.
- zip, archive, manifest, ordinary_manifest and ci: exact bytes/sha256 objects.
- feature_contract: complete normalized normal closure, preserving multiplicity.
- actual_rustc_commands: the three raw parsed first-party argv records.
- elf_bodies: six basename keys, each {bytes, sha256, magic_hex: "7f454c46"}.
- records: exact bytes/sha256 of acquisition.json, member-verification.json,
  archive.json, ci-execution.json, manifest.json, controls-manifest.json,
  normal-build.json and normal-rustc-contract.json, relative to directory.

Those eight small files are at G/ROLE/. Original manifests/CI/archive are byte
copies, never localized or rewritten. All remaining raw small tar evidence is at
G/ROLE/stream/records/ROLE/. The new member record includes every logical tar file
and all outer ZIP members. inventory.json is also retained.

This receipt does not bypass any original importer gate. The later 1377 importer
must still validate the same fixed archive, normal contract and localized views.

## Source-only validation status

The executor was unavailable during preparation. Public Git/API reads,
JavaScript source/hash/identity checks and orphan UTF-8 blob preservation ran.
Python AST parsing, fixture execution, artifact body downloading and this audit
did not run. fixtures.py contains only synthetic inert bytes and parser records;
its success would establish reader/parser mechanics, not actual artifact success.
Root must retain actual fixture/audit output separately. Historical lost receipts,
old measurements and these proposed runs must not be merged into one claim.
