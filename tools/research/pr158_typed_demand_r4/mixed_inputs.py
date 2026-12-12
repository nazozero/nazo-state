"""Relocated mixed input reader; historical argv is never rewritten or executed.

Only file lookup is relative to current origin/new roots. These recorded producer
paths remain evidence, including source/out-dir, linker inputs and shard probes.
"""
from pathlib import Path
import common as d

c = d.resume_common
Origin = d.resume_origin.Origin
command, check_demand = d.resume_verify.command, d.resume_verify.check_demand


def producer_root(item):
    path, relative = Path(item['path']), Path(item['retained_path'])
    c.require(path.is_absolute() and not relative.is_absolute() and relative.parts
              and '..' not in relative.parts, 'invalid historical retained path')
    root = path.parents[len(relative.parts)-1]
    c.require(root/relative == path, 'historical retained path does not match its producer root')
    return root


def check_baseline_cache(root, view, compiler, historical_root):
    provenance = c.read(c.STOCK/'cache-oracles/provenance.json')
    cache = view['cache_oracles']
    c.require(cache['complete'] is True and set(cache['cases']) == {'embedded','tcp'}
              and cache['provenance_sha256'] == c.digest(c.STOCK/'cache-oracles/provenance.json'), 'P cache gate is incomplete')
    server = view['binaries']['server']
    directories = sorted({str(Path(path).parent) for item in view['artifacts'] for path in item['filenames']})
    for kind,case in cache['cases'].items():
        label = 'cache-'+kind+'-oracle'
        binary = view['binaries'][label]
        names = provenance['direct_externs'][kind]
        selected = {name:view['linked_rlibs'][name]['relocation'] for name in names}
        link = command(root,'baseline-'+label+'-link',binary['actual_command'])
        argv = [compiler['path'],'--test',*c.stock.contracts.DRIVER_FLAGS,'--crate-name','pr158_cache_'+kind+'_oracle']
        argv += [x for directory in directories for x in ('-L','dependency='+directory)]
        argv += [x for name in names for x in ('--extern',name+'='+selected[name]['actual_path'])]
        argv += [str(Path(link['cwd'])/'tools/research/pr158_typed_lifecycle/cache-oracles'/(kind+'.rs')),
                 '-o',binary['source_path']]
        exact = provenance['exact_tests'][kind]
        c.require(binary['actual_command'] == argv and binary['linked_rlibs'] ==
                  {name:selected[name]['retained']['sha256'] for name in names}, 'P oracle linkage differs')
        c.require(case['passed'] is True and case['exact'] == exact and case['elf_sha256'] == binary['sha256']
                  and case['server_sha256'] == server['sha256'], 'P cache case/ELF identity differs')
        for phase,key,arguments in [('list','listing',['--list','--format','terse']),
                ('exact','output',[exact,'--exact','--test-threads=1','--nocapture','--color','never'])]:
            record = command(root,'baseline-'+label+'-'+phase,[binary['path'],*arguments])
            output = c.stock.payload_file(root,case[key+'_path'],case[key+'_sha256'])
            c.require(output == root/record['stdout']['path'] and output.stat().st_size == record['stdout']['bytes']
                      and case[key+'_sha256'] == record['stdout']['sha256']
                      and record['command_environment'] == dict(NAZO_SERVER_UNDER_TEST=server['path'],
                          NAZO_TEST_DATA_ROOT=str(historical_root/'oracle-data/baseline'/kind)), 'P cache command/output/arm differs')
            if phase == 'list':
                c.require(output.read_text().splitlines().count(exact+': test') == 1, 'P cache listing is not unique')
            else:
                c.require(output.read_text().count('test result: ok. 1 passed; 0 failed; 0 ignored;') == 1, 'P cache exact failed')


def verified_payload(payload, origin_path, review):
    output = Path(payload).resolve()
    root = output/'build'
    review_path = d.RESUME/'REVIEW.json'
    cfg = c.approve(c.read(review_path))
    c.require(d.canonical(c.inputs()) == d.RESUME_INPUTS_SHA256
              and c.digest(review_path) == d.RESUME_REVIEW_SHA256, 'immutable resume helper/review differs')
    receipt = c.read(root/'receipt.json')
    c.require(receipt['schema'] == c.SCHEMA and receipt['sources'] == cfg['sources']
              and receipt['profile'] == c.stock.contracts.PROFILE
              and receipt['performance_accepted'] is False and receipt['baseline_product_rebuilt'] is False,
              'mixed producer identity/scope differs')
    c.require(receipt['controller_inputs'] == c.inputs() and receipt['stock_inputs'] == c.stock.input_identities()
              and receipt['source_review_sha256'] == c.digest(review_path), 'resume helper/review changed')
    c.require(receipt['producer'] == dict(head=d.PRODUCER['sha'],tree=d.PRODUCER['tree'])
              and c.digest(root/'receipt.json') == review['artifact']['receipt_sha256'], 'mixed producer/receipt differs')
    origin = Origin(origin_path)
    c.require(receipt['origin'] == origin.proof(), 'mixed receipt replaced original producer history')
    c.stock.payload_file(root,'origin-reference.json',receipt['origin_reference_sha256'])
    plan = c.read(c.stock.payload_file(root,'plan.json',receipt['build_plan_sha256']))
    c.require(plan['schema'] == 'pr158-typed-lifecycle-resume-build-v1'
              and plan['resume_inputs'] == receipt['controller_inputs'] and plan['baseline_product_rebuild'] is False
              and plan['infra_head'] == receipt['producer']['head'] and plan['infra_tree'] == receipt['producer']['tree'],
              'new producer plan differs')
    toolchain = c.read(c.stock.payload_file(root,'installed-toolchain.json',receipt['installed_toolchain_sha256']))
    c.require(toolchain['compiler'] == receipt['compiler_elf']
              and toolchain['rustc'] == origin.pin['rustc'] and toolchain['cargo'] == origin.pin['cargo']
              and toolchain['historical_full_sysroot_equality_claimed'] is False, 'new toolchain relation differs')
    view = c.read(c.stock.payload_file(root,'builds/baseline/manifest.json',receipt['baseline_view_sha256']))
    c.require(view['schema'] == 'pr158-typed-resume-baseline-link-view-v1' and view['baseline_product_rebuilt'] is False
              and view['origin'] == origin.proof() and 'build_anchors' not in view
              and view['complete'] is True and view['extra_inputs_complete'] is True, 'P link view misrepresents historical freshness')
    historical = dict(origin=producer_root(view['binaries']['server']),
                      new=producer_root(view['binaries']['demand-driver']))
    roots = dict(origin=origin.root,new=root,origin_manifest=origin.manifest)
    runtime = {}
    for role in cfg['sources']:
        c.require(set(receipt['binaries'][role]) == set(c.stock.KINDS), 'mixed binary inventory differs')
        records = {}
        for kind,reference in receipt['binaries'][role].items():
            expected_scope = 'origin' if role == 'baseline' and kind in origin.binaries else 'new'
            c.require(reference['scope'] == expected_scope, 'binary uses the wrong producer namespace')
            if expected_scope == 'origin':
                c.require(reference == origin.binaries[kind], 'P ordinary binary differs from original producer')
            path = c.resolve(roots,reference)
            with path.open('rb') as stream:
                header = stream.read(20)
            c.require(header[:6] == b'\x7fELF\x02\x01' and int.from_bytes(header[18:20],'little') == 62, 'mixed input is not x86_64 ELF')
            path.chmod(path.stat().st_mode | 0o111)
            records[kind] = dict(path=str(path),bytes=reference['bytes'],sha256=reference['sha256'])
        source = cfg['sources'][role]
        runtime[role] = dict(source=dict(head=source['sha'],tree=source['tree'],dirty=False),binaries=records)
    c.require(receipt['binaries']['baseline']['wire-driver'] == receipt['binaries']['candidate']['wire-driver'],
              'both TCP arms must share the one new wire ELF')
    for kind,item in view['binaries'].items():
        c.require(item['path'] == str(historical[receipt['binaries']['baseline'][kind]['scope']]/receipt['binaries']['baseline'][kind]['path'])
                  and item['sha256'] == runtime['baseline']['binaries'][kind]['sha256'], 'P runtime/link view differs')
    pselected = {}
    for name,item in origin.selected(c.stock.EXTERNS).items():
        linked = view['linked_rlibs'][name]
        expected = dict(old_path=item['old_path'],actual_path=str(historical['origin']/item['retained']['path']),
                        retained=item['retained'])
        c.require(linked['source_path'] == item['old_path'] and linked['input_reference'] == item['retained']
                  and linked['path'] == expected['actual_path'] and linked['relocation'] == expected
                  and all(linked[key] == item['retained'][key] for key in ('bytes','sha256')),
                  'P historical link mapping differs from the immutable origin')
        pselected[name] = expected['actual_path']
    check_demand(root,roots,'baseline',view,pselected,receipt['compiler_elf'])
    check_baseline_cache(root,view,receipt['compiler_elf'],historical['new'])
    # This utility checks ONE actual fresh candidate manifest/cache closure.
    # The surrounding receipt stays explicitly mixed-producer, never v2.
    c.stock.verified_cache_evidence(root,receipt['candidate_validation'],'candidate')
    candidate = c.read(root/'builds/candidate/manifest.json')
    # These are producer observations only; D12 proves its own host/affinity.
    probes = {}
    for role,manifest in [('baseline',view),('candidate',candidate)]:
        paths = list((root/'commands').glob('*-'+role+'-shards.stdout'))
        c.require(len(paths) == 1, role+': current-host shard probe is missing')
        probe = command(root,role+'-shards',[manifest['binaries']['native-driver']['path'],'shards'])
        c.require(probe['stdout']['sha256'] == c.digest(paths[0])
                  and int(paths[0].read_text().strip()) == manifest['native_shards'], role+': current shard probe differs')
        probes[role] = probe
    c.require(view['native_shards'] == candidate['native_shards']
              and view['historical_native_shards'] == origin.manifest['native_shards']
              and probes['baseline']['cpus'] == probes['candidate']['cpus'], 'historical/current shard or affinity identity differs')
    anchors = candidate['build_anchors']
    c.require(anchors['first_party_artifacts'] and all(row['fresh'] is False for row in anchors['first_party_artifacts']),
              'candidate reused first-party build output')
    actual = c.stock.framework.first_party_commands('\n'.join(row['original'] for row in candidate['actual_rustc_commands']),
                                                  candidate['source_contract']['features'])
    c.require(actual == candidate['actual_rustc_commands'], 'candidate default compiler profile differs')
    for kind,item in candidate['binaries'].items():
        c.require(item['path'] == str(historical['new']/receipt['binaries']['candidate'][kind]['path'])
                  and item['sha256'] == runtime['candidate']['binaries'][kind]['sha256'], 'candidate runtime/actual manifest differs')
    nselected = {name:str(c.stock.stock_inputs.select_runtime_rlib(candidate,name,anchors['target_root'])) for name in c.stock.EXTERNS}
    ledger = c.read(root/'builds/candidate/link-inputs.json')
    for name,source in nselected.items():
        linked = candidate['linked_rlibs'][name]
        rows = [row for row in ledger['files'] if source in row['source_paths']]
        c.require(linked['source_path'] == source and len(rows) == 1
                  and all(rows[0][key] == linked[key] for key in ('bytes','sha256'))
                  and rows[0]['path'] == linked['retained_path'], 'N D rlib differs from the actual Cargo closure')
    check_demand(root,roots,'candidate',candidate,nselected,receipt['compiler_elf'])
    wire = view['binaries']['wire-driver']
    argv = [receipt['compiler_elf']['path'],*c.stock.contracts.DRIVER_FLAGS,'--check-cfg','cfg(wire_only)',
            '--check-cfg','cfg(embedded_commands)','--cfg','wire_only','--extern','libc='+pselected['libc']]
    wire_command = command(root,'shared-wire-driver',wire['actual_command'])
    argv += [str(Path(wire_command['cwd'])/'tools/research/pr158_typed_lifecycle/driver.rs'),'-o',wire['source_path']]
    c.require(wire['actual_command'] == argv and wire['product_dependencies'] == [], 'shared wire input/profile differs')
    return c.stock.frozen(),receipt,runtime
