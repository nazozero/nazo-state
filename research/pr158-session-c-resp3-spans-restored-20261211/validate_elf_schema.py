"""Labelled file-copy schemas only: bytes with ELF magic are never executed."""
import json
from pathlib import Path

import elf_evidence as evidence


def validate(output):
    output = Path(output)
    output.mkdir(parents=True, exist_ok=False)
    (output/'SYNTHETIC.txt').write_text('Synthetic file-copy schema; not executable ELF products, no compiler or subprocess.\n')
    source = output/'synthetic-sources'
    source.mkdir()
    inputs = {}
    for role in evidence.ROLES:
        path = source/role
        path.write_bytes(b'\x7fELFsynthetic-not-an-executable:'+role.encode())
        inputs[role] = dict(path=str(path), sha256=evidence.digest(path))
    archive = output/'positive-incremental'
    records = []
    for role in ('baseline-service', 'common-wire', 'candidate-service'):
        stage = evidence.archive(archive, {role:inputs[role]})
        records.append(str(stage))
        value = json.loads((archive/'archive.json').read_text())
        assert len(value['copies']) == len(records)
        assert value['complete'] == (len(records) == 3)
        try:
            evidence.require_complete(archive)
        except ValueError:
            assert len(records) < 3
        else:
            assert len(records) == 3
    after = evidence.verify_after(archive)
    assert json.loads(after.read_text())['archive_complete']
    try:
        evidence.archive(archive, {'baseline-service':inputs['baseline-service']})
    except ValueError:
        duplicate_rejected = True
    else:
        raise AssertionError('duplicate primary role silently overwritten')
    old_cap = evidence.MAX_ARCHIVE_BYTES
    try:
        evidence.MAX_ARCHIVE_BYTES = 1
        try:
            evidence.archive(output/'negative-cap', {'baseline-service':inputs['baseline-service']})
        except ValueError:
            cap_rejected = True
        else:
            raise AssertionError('declared body cap bypassed')
    finally:
        evidence.MAX_ARCHIVE_BYTES = old_cap
    partial = output/'partial-failure-state'
    evidence.archive(partial, {'baseline-service':inputs['baseline-service']})
    observed = json.loads(evidence.verify_after(partial).read_text())
    assert observed['complete'] and not observed['archive_complete'] and len(observed['missing_roles']) == 2
    result = dict(schema='synthetic-elf-copy-schema-v1', complete=True, product_executed=False,
                  compiler_executed=False, actual_product_elf=False,
                  three_incremental_stages=True, incomplete_cannot_enter_performance=True,
                  duplicate_role_rejected=duplicate_rejected, declared_cap_rejected=cap_rejected,
                  partial_failure_bodies_verified_without_completion_claim=True)
    (output/'result.json').write_text(json.dumps(result,indent=2)+'\n')
    return result
