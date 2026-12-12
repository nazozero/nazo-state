"""Verify one existing failed R2 payload without rewriting any producer record."""
from pathlib import Path
import common as c


class Origin:
    def __init__(self, root, *, bodies=True):
        self.bodies_verified = bodies
        self.root = Path(root).resolve()
        self.pin = c.config()['origin']
        for name,pin in self.pin['files'].items():
            c.file_at(self.root,name,pin)
        self.plan = c.read(self.root/'plan.json')
        self.manifest = c.read(self.root/'builds/baseline/manifest.json')
        self.ledger = c.read(self.root/'builds/baseline/link-inputs.json')
        status = c.read(self.root/'status.json')
        m, p, ledger = self.manifest,self.plan,self.ledger
        c.require(p['infra_head'] == self.pin['head'] and p['infra_tree'] == self.pin['tree']
                  and p['harness'] == c.stock.input_identities(), 'original R2 producer/controller differs')
        source = c.stock.SOURCES['baseline']
        c.require(m['source'] == dict(head=source['sha'],tree=source['tree'],dirty=False)
                  and m['complete'] is True and m['extra_inputs_complete'] is False
                  and status['status'] == 'HOLD_BUILD_FAILED' and status['timing_windows'] == 0,
                  'original failure boundary was changed')
        c.require(not (self.root/'builds/candidate').exists() and set(m['binaries']) == set(self.pin['old_binaries']),
                  'origin contains an unexpected candidate or extra ELF')
        c.require(m['rustc'] == self.pin['rustc'] and m['cargo'] == self.pin['cargo']
                  and m['compiler_elf'] == self.pin['compiler_elf'] and m['profile'] == c.stock.contracts.PROFILE,
                  'original compiler/profile identity differs')
        executed = c.stock.framework.first_party_commands('\n'.join(row['original'] for row in m['actual_rustc_commands']),
                                                        m['source_contract']['features'])
        c.require(executed == m['actual_rustc_commands'], 'original actual Rust compiler records differ')
        anchors = m['build_anchors']
        c.require(anchors['first_party_artifacts'] and all(row['fresh'] is False for row in anchors['first_party_artifacts']),
                  'original first-party freshness is missing')
        for row in anchors['first_party_rustc']:
            c.require(Path(row['source']).is_relative_to(anchors['source_root'])
                      and Path(row['out_dir']).is_relative_to(anchors['target_root']), 'original source/out-dir crossed roots')
        c.require(ledger['complete'] is True and ledger['cargo_build_succeeded'] is True
                  and ledger['role'] == 'baseline' and ledger['target'] == anchors['target_root']
                  and len(ledger['files']) == self.pin['link_input_count'] == 268
                  and not ledger['missing'] and not ledger['errors'], 'original reported link inventory is incomplete')
        self.mapping = {}
        for row in ledger['files']:
            path = c.file_at(self.root,row['path'],row if bodies else None)
            for old_path in row['source_paths']:
                c.require(Path(old_path).is_relative_to(anchors['target_root']) and old_path not in self.mapping,
                          'ambiguous or foreign original link input')
                self.mapping[old_path] = dict(old_path=old_path,actual_path=str(path),
                    retained=dict(scope='origin',path=row['path'],bytes=row['bytes'],sha256=row['sha256']))
        self.binaries = {}
        for kind,pin in self.pin['old_binaries'].items():
            historical = m['binaries'][kind]
            c.require(all(historical[key] == pin[key] for key in ('retained_path','bytes','sha256')), 'original ELF record differs')
            record = dict(scope='origin',path=pin['retained_path'],bytes=pin['bytes'],sha256=pin['sha256'])
            path = c.file_at(self.root,record['path'],record if bodies else None)
            if bodies:
                with path.open('rb') as stream:
                    header = stream.read(20)
                c.require(header[:6] == b'\x7fELF\x02\x01' and int.from_bytes(header[18:20],'little') == 62,
                          'original product is not x86_64 ELF')
                path.chmod(path.stat().st_mode | 0o111)
            self.binaries[kind] = record
        metadata_names = [name for name in self.pin['files'] if name.endswith('metadata-baseline.stdout')]
        c.require(len(metadata_names) == 1, 'original service metadata is missing or ambiguous')
        self.version_ref = dict(scope='origin',path=metadata_names[0],**self.pin['files'][metadata_names[0]])
        self.package = c.service_version(c.read(self.root/metadata_names[0]),m)
        c.require(Path(self.package['manifest_path']).is_relative_to(anchors['source_root']), 'original package is outside its source root')

    def selected(self, names):
        result = {}
        for name in names:
            old = str(c.stock.stock_inputs.select_runtime_rlib(self.manifest,name,self.ledger['target']))
            c.require(old in self.mapping, 'selected original runtime rlib was not retained: '+name)
            result[name] = self.mapping[old]
        return result

    def proof(self):
        return dict(schema='pr158-typed-lifecycle-origin-reference-v1',
            run_id=self.pin['run_id'],artifact_id=self.pin['artifact_id'],head=self.pin['head'],
            original_status='HOLD_BUILD_FAILED',original_timing_windows=0,
            manifest_sha256=self.pin['files']['builds/baseline/manifest.json']['sha256'],
            plan_sha256=self.pin['files']['plan.json']['sha256'],
            link_inventory_sha256=self.pin['files']['builds/baseline/link-inputs.json']['sha256'],
            reported_link_files_verified=268 if self.bodies_verified else 0,
            body_verification='all reported files' if self.bodies_verified else 'metadata only',
            original_producer_roots_preserved=True,
            relocation_rule='actual_path = separately downloaded origin root / unchanged ledger.files[].path',
            original_toolchain_closure_reconstructed=False,baseline_product_rebuilt=False)


def artifact_metadata(artifact, run):
    pin = c.config()['origin']
    c.require(all(artifact[key] == wanted for key,wanted in
                  [('id',pin['artifact_id']),('name',pin['artifact_name']),('size_in_bytes',pin['archive_bytes']),
                   ('digest',pin['github_archive_digest']),('expired',False)]), 'original artifact metadata differs')
    c.require(artifact['workflow_run']['id'] == pin['run_id'] and artifact['workflow_run']['head_sha'] == pin['head'],
              'artifact belongs to another producer')
    c.require(run['id'] == pin['run_id'] and run['head_sha'] == pin['head'] and run['run_attempt'] == pin['attempt']
              and run['status'] == 'completed' and run['conclusion'] == 'failure', 'original failed run boundary differs')
