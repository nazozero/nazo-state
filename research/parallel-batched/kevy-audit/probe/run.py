#!/usr/bin/env python3
"""Run the process-crash counterexample without modifying Kevy sources."""
import argparse, hashlib, json, os, pathlib, subprocess, tempfile
parser = argparse.ArgumentParser()
parser.add_argument('--bin', required=True, type=pathlib.Path)
parser.add_argument('--output', type=pathlib.Path)
args = parser.parse_args()
source = pathlib.Path(__file__).resolve().parent
out = args.output.resolve() if args.output else pathlib.Path(tempfile.mkdtemp(prefix='kevy-cross-shard-crash-'))
out.mkdir(parents=True, exist_ok=True)
data = out / 'data'
data.mkdir(exist_ok=False)
hook = out / 'crash_after_sync.so'
subprocess.run(['cc', '-shared', '-fPIC', '-O2', str(source/'crash_after_sync.c'), '-ldl', '-o', str(hook)], check=True)
rows = []
def run(mode, env=None):
    p = subprocess.run([str(args.bin.resolve()), mode, str(data)], env=env, text=True, capture_output=True)
    row = {'mode':mode, 'exit_code':p.returncode, 'stdout':p.stdout, 'stderr':p.stderr}
    rows.append(row)
    print(json.dumps(row, ensure_ascii=False))
    return p
assert run('init').returncode == 0
env = os.environ.copy()
env['LD_PRELOAD'] = str(hook)
env['KEVY_PROBE_ARM'] = str(out/'armed')
assert run('txn', env).returncode == 88
files = {p.name:{'size':p.stat().st_size, 'sha256':hashlib.sha256(p.read_bytes()).hexdigest()} for p in data.iterdir() if p.is_file()}
assert run('inspect').returncode == 0
result = {'kevy_registry_version':'7.0.0','registry_vcs_sha':'e756b61f68c90f889757914eed4ebe608e1ea0dd','results':rows,'files_before_recovery':files}
(out/'results.json').write_text(json.dumps(result, ensure_ascii=False, indent=2)+'\n')
print(f'evidence: {out}')
