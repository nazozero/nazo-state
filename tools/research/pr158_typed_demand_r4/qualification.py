"""Current R4 source/launch envelope, separate from the old D private gates."""
import os
from pathlib import Path
import sys

import common as c
import mixed_inputs


def qualify(payload, origin, review_path):
    config = c.config(execution=True)
    review = c.read(review_path)
    c.require(review['schema'] == 'pr158-typed-demand-r4-review-v2'
              and review['decision'] == 'PASS_FOR_DESCRIPTIVE_SCREEN'
              and review['reviewed_by'].strip() and review['reviewed_at'].strip()
              and review['subset_method_and_scope_reviewed'] is True
              and review['mixed_sources_and_ordinary_reviewed'] is True, 'D12 root review is pending')
    c.require(review['controller_inputs'] == c.inputs(), 'D12 review binds different helper bytes')
    artifact = review['artifact']
    c.require(artifact['run_id'] == c.PRODUCER['run_id'] and type(artifact['id']) is int and artifact['id'] > 0
              and artifact['name'] == 'typed-lifecycle-link-resume-'+str(c.PRODUCER['run_id'])
              and artifact['archive_digest'].startswith('sha256:') and artifact['size_in_bytes'] > 0
              and artifact['evidence'].strip(), 'actual mixed producer artifact identity is missing')
    old = c.resume_common.config()['origin']
    expected_origin = dict(run_id=old['run_id'],id=old['artifact_id'],name=old['artifact_name'],
                           archive_digest=old['github_archive_digest'])
    c.require(review['origin_artifact'] == expected_origin, 'D12 replaced the original P artifact')
    _, receipt, localized = mixed_inputs.verified_payload(payload, origin, review)
    payload = Path(payload).resolve()
    build = payload/'build'
    receipt_sha = c.digest(build/'receipt.json')
    driver_sources = {name:pin for name,pin in receipt['stock_inputs'].items()
                      if name.startswith('demand-driver/') and name.endswith('.rs')}
    c.require(len(driver_sources) == 7, 'seven unchanged original D Rust inputs required')
    # Root reviews the first ordinary result. Its statistical conclusion is not
    # promoted into D12 adoption or substituted for D12's own AA qualification.
    prior = review['ordinary']
    c.require(prior['reviewed'] is True and prior['evidence'].strip(), 'first ordinary evidence is unreviewed')
    evidence = {name:c.read(c.stock.payload_file(payload/'measurements',filename,prior[name+'_sha256']))
                for name,filename in [('plan','plan.json'),('result','result.json'),('owned','owned-execution.json')]}
    machine = c.read(c.stock.payload_file(payload,'machine-qualification.json',prior['machine_qualification_sha256']))
    binaries = {r:{k:item['sha256'] for k,item in m['binaries'].items()} for r,m in localized.items()}
    c.require(evidence['plan']['receipt_sha256'] == receipt_sha and evidence['plan']['sources'] == config['sources']
              and evidence['plan']['binaries'] == binaries and machine['receipt_sha256'] == receipt_sha
              and machine['binaries'] == binaries and machine['status'] == 'PASS_FOR_DESCRIPTIVE_MEASUREMENT',
              'first ordinary/source qualification belongs to different inputs')
    owned = evidence['owned']
    c.require(owned['complete'] is True and owned['outer_group_absent'] is True
              and owned['plan_sha256'] == prior['plan_sha256'] and owned['performance_accepted'] is False
              and owned['runner']['complete'] is True and owned['runner']['quiescent'] is True
              and owned['runner']['exit_code'] == 0, 'first ordinary process did not finish cleanly')
    c.require(evidence['result']['performance_accepted'] is False
              and evidence['result']['status'] in ('COMPLETE_DESCRIPTIVE_ONLY','HOLD_PARTIAL_OR_AA'),
              'first ordinary result has no supported descriptive status')
    identities = {}
    for role, pin in c.stock.SOURCES.items():
        manifest = c.read(build/'builds'/role/'manifest.json')
        driver = manifest['binaries']['demand-driver']
        c.require(driver['source_commit'] == config['driver_source'] == '7e98d1d499cf23cafb4a4dce5ac444403b744f27'
                  and driver['measured'] is False, role+': D source identity differs')
        manifest_sha = receipt['baseline_view_sha256'] if role == 'baseline' else receipt['candidate_validation']['build_manifests'][role]
        identities['parent' if role == 'baseline' else 'candidate'] = dict(commit=pin['sha'],tree=pin['tree'],
            executables={name:localized[role]['binaries'][key] for name,key in [('driver','demand-driver'),('server','server')]},
            producer_references={name:receipt['binaries'][role][key] for name,key in [('driver','demand-driver'),('server','server')]},
            common_driver_sources=driver_sources, stock_manifest_sha256=manifest_sha,
            stock_cache_oracles=manifest['cache_oracles'])
    return dict(schema='pr158-typed-demand-r4-qualified-inputs-v2',sources=config['sources'],
        mixed_producer=c.PRODUCER,artifact=artifact,origin_artifact=expected_origin,receipt_sha256=receipt_sha,
        stock_plan_sha256=receipt['build_plan_sha256'],review_sha256=c.digest(review_path),
        controller_inputs=c.inputs(),stock_controller_inputs=receipt['stock_inputs'],
        resume_controller_inputs=receipt['controller_inputs'],ordinary_evidence=prior,
        identities=identities,optimized_cache_gate='actual mixed-producer same-runtime Embedded and TCP exacts on both arms',
        producer_shards_are_historical_only=True,old_D_private_gate_reused=False,performance_accepted=False)


def plan_at(root):
    plan_path = Path(root)/'plan.json'
    plan = c.read(plan_path)
    c.require(plan['schema'] == 'pr158-typed-demand-r4-execution-v1' and plan['config'] == c.config(execution=True)
              and plan['controller_inputs'] == c.inputs() and plan['performance_accepted'] is False,
              'D12 execution plan or input identity changed')
    c.require(plan['method_protocol_sha256'] == c.original.PROTOCOL_SHA256
              and plan['stock_controller_inputs'] == c.stock.input_identities()
              and plan['resume_controller_inputs'] == c.resume_common.inputs(), 'D12 method/stock helper changed')
    proof = c.read(c.stock.payload_file(Path(root).resolve(), 'qualification.json', plan['qualification_sha256']))
    c.require(proof['schema'] == 'pr158-typed-demand-r4-qualified-inputs-v2'
              and proof['controller_inputs'] == plan['controller_inputs']
              and proof['stock_controller_inputs'] == plan['stock_controller_inputs']
              and proof['resume_controller_inputs'] == plan['resume_controller_inputs']
              and proof['sources'] == c.stock.SOURCES and proof['mixed_producer'] == c.PRODUCER
              and proof['performance_accepted'] is False, 'D12 source qualification differs')
    c.stock.payload_file(Path(root).resolve(), 'review.json', proof['review_sha256'])
    return plan_path, plan, proof


def identities(proof, comparison, *, rehash=False):
    result = dict(parent=proof['identities']['parent'],
                  peer=proof['identities']['parent' if comparison == 'AA' else 'candidate'])
    if rehash:
        for value in result.values():
            for item in value['executables'].values():
                path = Path(item['path'])
                c.require(path.is_file() and path.stat().st_size == item['bytes'] and c.digest(path) == item['sha256'],
                          'immutable D12 driver/server changed')
    c.require(result['parent']['common_driver_sources'] == result['peer']['common_driver_sources'],
              'D12 arms use different driver sources')
    return result


def validate_launch(plan_path, expected_sha, comparison):
    plan_path = Path(plan_path).resolve()
    c.require(c.digest(plan_path) == expected_sha, 'D12 panel plan changed')
    _, plan, proof = plan_at(plan_path.parent)
    output, work, storage = (Path(plan[name]).resolve() for name in ('output','work','storage'))
    c.require(plan_path == output/'plan.json' and storage == work/'storage'
              and not output.is_relative_to(work) and not work.is_relative_to(output), 'D12 directory ownership differs')
    c.require(plan['directories'] == {name:c.stock.directory_identity(path) for name,path in
              [('output',output),('work',work),('storage',storage)]}, 'D12 directory incarnation changed')
    c.require(set(plan['driver_environment']) <= c.stock.DRIVER_OS_ENV
              and all(isinstance(value,str) for value in plan['driver_environment'].values()), 'D12 environment changed')
    owner = plan['owner']
    c.require(os.getppid() == owner['pid'] and c.stock.start_ticks(owner['pid']) == owner['start_ticks']
              and os.getpid() == os.getpgrp() == os.getsid(0), 'D12 panel is not its owned process group')
    base = output/'commands'/c.command_base(comparison)
    for fd,suffix in ((1,'.stdout'),(2,'.stderr')):
        actual, expected = os.fstat(fd), base.with_suffix(suffix).stat()
        c.require((actual.st_dev,actual.st_ino) == (expected.st_dev,expected.st_ino), 'D12 panel bypassed owned output handles')
    command = c.read(base.with_suffix('.json'))
    c.require(plan['python_executable'] == sys.executable, 'D12 owned Python interpreter differs')
    expected = c.panel_command(plan_path, expected_sha, comparison, plan['controller_root'], plan['python_executable'])
    c.require(command['command'] == expected and 'finished_utc' not in command, 'D12 panel lacks an active owned command')
    c.stock.validate_held_lock(plan['lock'])
    if comparison in ('AA','AB'):
        smoke = c.read(output/'smoke-analysis.json')
        c.require(smoke['valid'] is True and smoke['cells'] == 24
                  and smoke['source_qualification_sha256'] == plan['qualification_sha256'], 'D12 smoke gate has not passed')
    if comparison == 'AB':
        aa = c.read(output/'aa-pre-ab-reaudit.json')
        c.require(aa['valid'] is True and aa['panel_order'] == ['AA']
                  and aa['aa_gate']['ab_allowed'] is True
                  and aa['panels'][0]['source_qualification_sha256'] == plan['qualification_sha256'],
                  'D12 AB lacks a fresh complete AA re-audit')
    return plan, proof


def execution_envelope(folder, meta, p):
    folder = Path(folder).resolve()
    plan_path, plan, proof = plan_at(folder.parent)
    phase = meta['comparison']
    c.require(folder.name == c.panel_name(phase) and meta['schema'] == c.PANEL_SCHEMA
              and meta['protocol'] == p and meta['qualification_sha256'] == plan['qualification_sha256']
              and meta['plan_sha256'] == c.digest(plan_path)
              and meta['identities'] == identities(proof, phase), 'D12 panel source/plan envelope differs')
    command = c.read(folder.parent/'commands'/(c.command_base(phase)+'.json'))
    expected = c.panel_command(Path(plan['output'])/'plan.json', c.digest(plan_path), phase,
                               plan['controller_root'], plan['python_executable'])
    c.require(command['command'] == expected and command['exit'] == 0 and command['timeout'] is False
              and command['quiescent'] is True, 'D12 panel command was incomplete or not quiescent')
    topology = plan['cpu_topology']
    c.require(c.canonical(topology) == plan['cpu_topology_sha256'], 'D12 topology identity differs')
    c.require(meta['global_deadline_ns'] == plan['deadline_ns']
              and plan['deadline_ns'] - plan['started_ns'] == 16200*1_000_000_000, 'original D global budget changed')
    return dict(started_ns=plan['started_ns'], deadline_ns=plan['deadline_ns'],
        server_cpus=','.join(map(str,topology['server_cpus'])), driver_cpus=','.join(map(str,topology['driver_cpus'])),
        source_qualification_sha256=plan['qualification_sha256'], cpu_topology_sha256=plan['cpu_topology_sha256'])
