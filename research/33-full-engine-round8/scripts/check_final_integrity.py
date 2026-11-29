#!/usr/bin/env python3
"""Bind final staged artifacts and frozen inputs, without rerunning measurements."""
import argparse
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[3]
BASE = Path('research/33-full-engine-round8')
OUTPUT = BASE / 'audit/FINAL_INTEGRITY.json'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    if not __debug__:
        raise RuntimeError('run without optimized Python')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--verify', action='store_true', help='verify published file digests only; no local ELF required')
    args = parser.parse_args()
    os.chdir(ROOT)
    os.sched_setaffinity(0, {0})
    with open('/tmp/nazo-state-round5-timing.lock', 'a+b') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        held = os.fstat(lock.fileno())
        named = os.stat('/tmp/nazo-state-round5-timing.lock')
        assert (held.st_dev, held.st_ino) == (named.st_dev, named.st_ino)
        if args.verify:
            data = json.loads(OUTPUT.read_text())
            for item in data['artifacts']:
                assert digest(Path(item['path'])) == item['sha256'], item['path']
            for name, wanted in data['frozen_source_sha256'].items():
                assert digest(Path(name)) == wanted, name
            print(json.dumps(dict(status='passed', artifact_count=len(data['artifacts']),
                                  frozen_source_count=len(data['frozen_source_sha256']),
                                  benchmark_executed=False)))
            return

        builds = ['audit/BUILD_normal.json', 'audit/BUILD_phases.json',
                  'unlock-order/validation/BUILD_NORMAL_BINDING.json',
                  'scheduler-diagnostic/validation/BUILD_TEST_RECEIPT.json']
        sources, binaries = {}, []
        for name in builds:
            path = BASE / name
            build = json.loads(path.read_text())
            for source, wanted in build['source_sha256'].items():
                assert source not in sources or sources[source] == wanted
                assert digest(Path(source)) == wanted, source
                sources[source] = wanted
            binary = Path(build['binary'])
            assert digest(binary) == build['binary_sha256'], str(binary)
            binaries.append(dict(build_receipt=str(path), build_sha256=digest(path),
                                 path=str(binary), sha256=build['binary_sha256']))

        changed = subprocess.check_output(['git', 'diff', '--cached', '--name-only', '-z']).decode().split('\0')
        assert all(not name or name.startswith(str(BASE) + '/') for name in changed)
        entries = subprocess.check_output(['git', 'ls-files', '--stage', '-z', '--', str(BASE)]).split(b'\0')
        artifacts = []
        for entry in entries:
            if not entry:
                continue
            meta, raw_name = entry.split(b'\t', 1)
            mode, blob, stage = meta.decode().split()
            name = raw_name.decode()
            if name == str(OUTPUT):
                continue
            assert stage == '0' and mode in ('100644', '100755'), name
            assert '/target/' not in name and '/bin/' not in name and '/results/campaign/' not in name, name
            path = Path(name)
            assert path.is_file() and not path.is_symlink(), name
            content = path.read_bytes()
            assert not content.startswith(b'\x7fELF'), name
            computed_blob = hashlib.sha1(b'blob ' + str(len(content)).encode() + b'\0' + content).hexdigest()
            assert computed_blob == blob, 'worktree differs from index: ' + name
            artifacts.append(dict(path=name, bytes=len(content), git_blob=blob,
                                  sha256=hashlib.sha256(content).hexdigest()))

        docs = ['README.md', 'RESUME.md', 'REPORT.zh_CN.md', 'F_HANDOFF.md',
                'MEASUREMENTS_C1.md', 'audit/DIAGNOSTIC_FINDINGS.md']
        links = []
        for name in docs:
            doc = BASE / name
            for match in re.finditer(r'\[[^\]\n]*\]\(([^)\n]+)\)', doc.read_text()):
                target = match.group(1)
                if re.match(r'[a-zA-Z][a-zA-Z0-9+.-]*:', target) or target.startswith('#'):
                    continue
                target = target.split('#', 1)[0]
                resolved = (doc.parent / target).resolve()
                assert resolved.exists(), f'{doc}: {target}'
                assert resolved.is_relative_to(ROOT), target
                links.append(dict(document=str(doc), target=target))

        prefix = json.loads((BASE / 'results/original-prefix/RECONSTRUCTION_CHECK.json').read_text())
        assert prefix['original_damaged_archive_reconstruction_byte_comparison'] is True
        assert prefix['job_164_complete_stdout_recovered'] is False
        for name, count in [('io-suffix-archive', 706), ('c2-archive', 183)]:
            value = json.loads((BASE / 'results' / name / 'ROUNDTRIP_CHECK.json').read_text())
            assert value['status'] == 'verified_exact_original_files'
            assert value['original_to_restored_files_checked'] == count
        for name, count in [('phases-archive', 39), ('scheduler-archive', 21)]:
            folder = BASE / 'results' / name
            value = json.loads((folder / 'ROUNDTRIP_CHECK.json').read_text())
            assert value['status'] == 'passed' and value['source_file_count'] == count
            assert value['all_restored_file_bytes_identical'] is True
            assert value['archive_sha256'] == digest(folder / 'campaign.tar.xz')
            assert value['original_audit_sha256'] == digest(folder / 'INDEPENDENT_AUDIT.json')

        c1 = json.loads((BASE / 'results/processed-c1/IO_RECOVERY_AUDIT.json').read_text())
        c2 = json.loads((BASE / 'results/processed-c2/INDEPENDENT_AUDIT.json').read_text())
        assert c1['status'] == 'passed_with_unavailable_attempt' and c1['measurements_complete'] is False
        assert c1['accounted_attempts'] == 282 and c1['original_unlocked_records'] == 164
        assert c2['status'] == 'passed'
        now = os.stat('/tmp/nazo-state-round5-timing.lock')
        assert (held.st_dev, held.st_ino) == (now.st_dev, now.st_ino)
        result = dict(status='passed', generated_utc=datetime.now(timezone.utc).isoformat(),
                      pre_completion_parent=subprocess.check_output(['git', 'rev-parse', 'HEAD']).decode().strip(),
                      scope='File/source/ELF/link/receipt integrity, not another numeric audit or performance experiment.',
                      artifact_count=len(artifacts), artifact_bytes=sum(x['bytes'] for x in artifacts),
                      artifacts=artifacts, frozen_source_sha256=sources, measured_binaries=binaries,
                      local_document_link_count=len(links), local_document_links=links,
                      lock_device=held.st_dev, lock_inode=held.st_ino, lock_path_stable=True,
                      all_current_artifact_bytes_equal_staged_git_blobs=True,
                      unknown_attempt_164_preserved=True, normal_and_diagnostic_claims_separate=True,
                      benchmark_executed=False, main_merge_executed=False,
                      self_excluded=str(OUTPUT))
        OUTPUT.write_text(json.dumps(result, indent=2, ensure_ascii=False, sort_keys=True) + '\n')
        print(json.dumps({key: value for key, value in result.items()
                          if key not in ('artifacts', 'frozen_source_sha256', 'local_document_links', 'measured_binaries')}))


if __name__ == '__main__':
    main()
