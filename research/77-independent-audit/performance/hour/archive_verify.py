"""Validate an original service hour ZIP against its Actions index, frozen source, and admission plan."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import zipfile

spec=importlib.util.spec_from_file_location('hour_verify',Path(__file__).with_name('verify.py'))
hour_verify=importlib.util.module_from_spec(spec)
spec.loader.exec_module(hour_verify)
SOURCE='ce9613752e4dcde5eaca050302e612e53300a7e2'
DIGESTS={'Cargo.lock':'9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02',
         'acceptance/Cargo.lock':'48daf4e1c457ac1ca3870fde4b193ee7eef2a1268ab0d1c6b48c34d63c24f5d7',
         'docs/convergence/source-manifest.json':'8235451b8ba0bfc04b41f104421c16cefb4a236e0ec1db62c23ee90f6b078d99'}

def check(index, archive, mode):
    header=json.loads(index.read_bytes())
    dg=hashlib.sha256(archive.read_bytes()).hexdigest()
    assert 'sha256:'+dg==header['digest'] and archive.stat().st_size==header['size_in_bytes']
    with tempfile.TemporaryDirectory() as temp,zipfile.ZipFile(archive) as z:
        root=Path(temp)
        for item in z.infolist():
            p=Path(item.filename)
            assert not p.is_absolute() and '..' not in p.parts and item.file_size<=20000000
        z.extractall(root)
        raw_inputs={name:sha for sha,name in (line.split(maxsplit=1) for line in (root/'inputs.sha256').read_text().splitlines())}
        for name,expected in DIGESTS.items():
            assert raw_inputs[name]==expected
        assert hashlib.sha256((root/'Cargo.lock').read_bytes()).hexdigest()==DIGESTS['Cargo.lock']
        assert (root/'source-status').read_bytes()==b''
        compiler=(root/'compiler.txt').read_text()
        assert 'rustc 1.100.0' in compiler and '0ef1bc386059596dada8fb65b50425aab2ea637a' in compiler and 'cargo 1.100.0' in compiler
        run=root/'run'
        plan=json.loads((run/'preregistration.json').read_bytes())
        selection=json.loads((run/'selection.json').read_bytes())
        assert plan['mode']==mode and plan['source']==SOURCE and plan['duration_seconds']==3600
        decisions=[];audits={}
        for rate in plan['rates']:
            passes=[]
            for rep in range(1,plan['admission_repeats']+1):
                step=run/f'admission-{rate}-{rep}'
                row=hour_verify.inspect(step)
                assert row['source']==SOURCE and row['mode']==mode and row['rate']==rate and row['seconds']==plan['admission_seconds']
                assert row['live_elf_verified']
                audits[step.name]=row
                passes.append(row['delivery_gate'])
            decisions.append(dict(rate=rate,repeats=passes))
            if all(passes):
                assert selection['rate']==rate
                break
        assert decisions and all(decisions[-1]['repeats'])
        assert set(audits)=={step.name for step in run.glob('admission-*') if step.is_dir()}
        hour=hour_verify.inspect(run/'hour')
        assert hour['source']==SOURCE and hour['mode']==mode and hour['rate']==selection['rate'] and hour['seconds']==selection['seconds']==3600
        assert hour['live_elf_verified'] and all(a['service_elf']==hour['service_elf'] for a in audits.values())
        assert hour['service_elf'] in plan['sha256'].values()
        return dict(artifact_id=header['id'],artifact_name=header['name'],action_run=46689187599,
                    artifact_sha256=dg,bytes=archive.stat().st_size,build_inputs=raw_inputs,
                    compiler=compiler,decisions=decisions,selected_rate=selection['rate'],admissions=audits,hour=hour)

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('index',type=Path)
    p.add_argument('archive',type=Path)
    p.add_argument('mode',choices=['memory','sync'])
    arg=p.parse_args()
    print(json.dumps(check(arg.index,arg.archive,arg.mode),indent=2))
