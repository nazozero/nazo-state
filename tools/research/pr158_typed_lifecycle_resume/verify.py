"""Machine qualification of mixed producers, never an invented R2 v2 receipt."""
from pathlib import Path
import common as c
from origin import Origin


def command(root, label, argv):
    paths = list((root/'commands').glob('*-'+label+'.json'))
    c.require(len(paths) == 1, 'missing/ambiguous resumed command: '+label)
    record = c.read(paths[0])
    c.require(record['command'] == argv and record['exit'] == 0 and record['timeout'] is False
              and record['quiescent'] is True, 'resumed command did not complete cleanly: '+label)
    return record


def check_demand(root, roots, role, manifest, selected, compiler):
    driver = manifest['binaries']['demand-driver']
    version = driver['package_version']
    package = c.service_version(c.read(c.resolve(roots,version['metadata'])),
                                roots['origin_manifest'] if role == 'baseline' else manifest)
    c.require(version['package'] == package and version['actual_environment'] == dict(CARGO_PKG_VERSION=package['version']),
              role+': actual service package version differs')
    directories = sorted({str(Path(path).parent) for item in manifest['artifacts'] for path in item['filenames']})
    actual = command(root,role+'-demand-driver',driver['actual_command'])
    argv = [compiler['path'],*c.stock.contracts.DRIVER_FLAGS,'--crate-name','lua_path_bench']
    argv += [x for directory in directories for x in ('-L','dependency='+directory)]
    argv += [x for name in c.stock.EXTERNS for x in ('--extern',name+'='+selected[name])]
    argv += [str(Path(actual['cwd'])/'tools/research/pr158_typed_lifecycle/demand-driver/lua_path_bench.rs'),
             '-o',driver['source_path']]
    c.require(driver['actual_command'] == argv
              and actual['actual_explicit_compile_environment'] == version['actual_environment']
              and driver['source_commit'] == '7e98d1d499cf23cafb4a4dce5ac444403b744f27'
              and driver['linked_rlibs'] == {name:manifest['linked_rlibs'][name]['sha256'] for name in c.stock.EXTERNS},
              role+': demand link inputs/flags/version differ')


def check_baseline_cache(root, roots, view, origin, compiler):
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
        selected = origin.selected(names)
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
                          NAZO_TEST_DATA_ROOT=str(root/'oracle-data/baseline'/kind)), 'P cache command/output/arm differs')
            if phase == 'list':
                c.require(output.read_text().splitlines().count(exact+': test') == 1, 'P cache listing is not unique')
            else:
                c.require(output.read_text().count('test result: ok. 1 passed; 0 failed; 0 ignored;') == 1, 'P cache exact failed')


def verified_payload(payload, origin_path, review_path):
    root = Path(payload).resolve()
    cfg = c.approve(c.read(review_path))
    receipt = c.read(root/'receipt.json')
    c.require(receipt['schema'] == c.SCHEMA and receipt['sources'] == cfg['sources']
              and receipt['profile'] == c.stock.contracts.PROFILE
              and receipt['performance_accepted'] is False and receipt['baseline_product_rebuilt'] is False,
              'mixed producer identity/scope differs')
    c.require(receipt['controller_inputs'] == c.inputs() and receipt['stock_inputs'] == c.stock.input_identities()
              and receipt['source_review_sha256'] == c.digest(review_path), 'resume helper/review changed')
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
        c.require(item['path'] == runtime['baseline']['binaries'][kind]['path']
                  and item['sha256'] == runtime['baseline']['binaries'][kind]['sha256'], 'P runtime/link view differs')
    pselected = {name:item['actual_path'] for name,item in origin.selected(c.stock.EXTERNS).items()}
    check_demand(root,roots,'baseline',view,pselected,receipt['compiler_elf'])
    check_baseline_cache(root,roots,view,origin,receipt['compiler_elf'])
    # This utility checks ONE actual fresh candidate manifest/cache closure.
    # The surrounding receipt stays explicitly mixed-producer, never v2.
    c.stock.verified_cache_evidence(root,receipt['candidate_validation'],'candidate')
    candidate = c.read(root/'builds/candidate/manifest.json')
    probes = {}
    for role,manifest in [('baseline',view),('candidate',candidate)]:
        paths = list((root/'commands').glob('*-'+role+'-shards.stdout'))
        c.require(len(paths) == 1, role+': current-host shard probe is missing')
        probe = command(root,role+'-shards',[runtime[role]['binaries']['native-driver']['path'],'shards'])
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
        c.require(item['path'] == runtime['candidate']['binaries'][kind]['path']
                  and item['sha256'] == runtime['candidate']['binaries'][kind]['sha256'], 'candidate runtime/actual manifest differs')
    nselected = {name:str(c.stock.stock_inputs.select_runtime_rlib(candidate,name,anchors['target_root'])) for name in c.stock.EXTERNS}
    check_demand(root,roots,'candidate',candidate,nselected,receipt['compiler_elf'])
    wire = view['binaries']['wire-driver']
    argv = [receipt['compiler_elf']['path'],*c.stock.contracts.DRIVER_FLAGS,'--check-cfg','cfg(wire_only)',
            '--check-cfg','cfg(embedded_commands)','--cfg','wire_only','--extern','libc='+pselected['libc']]
    wire_command = command(root,'shared-wire-driver',wire['actual_command'])
    argv += [str(Path(wire_command['cwd'])/'tools/research/pr158_typed_lifecycle/driver.rs'),'-o',wire['source_path']]
    c.require(wire['actual_command'] == argv and wire['product_dependencies'] == [], 'shared wire input/profile differs')
    return c.stock.frozen(),receipt,runtime
