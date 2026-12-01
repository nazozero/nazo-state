"""Serial clean release builds; pass two source roots and an output directory."""
import argparse, json, os, pathlib, resource, shutil, subprocess, tempfile, time

def run(src, label, iteration, out):
    with tempfile.TemporaryDirectory(dir=os.environ.get('TMPDIR')) as tmp:
        target = pathlib.Path(tmp)
        cmd = ['cargo', 'build', '--locked', '--offline', '--release', '-j1',
               '--manifest-path', str(src/'research/75-service/Cargo.toml'), '--bin', 'nazo-service-research']
        started = time.monotonic()
        process = subprocess.Popen(cmd, env=dict(os.environ, CARGO_TARGET_DIR=tmp),
                                   stdout=open(out/f'build-{label}-{iteration}.log','w'), stderr=subprocess.STDOUT)
        _, status, usage = os.wait4(process.pid, 0)
        process.returncode = os.waitstatus_to_exitcode(status)
        if process.returncode:
            raise RuntimeError(f'{label} build: {process.returncode}')
        elapsed = time.monotonic()-started
        elf = target/'release/nazo-service-research'
        dest = out/label
        shutil.copy2(elf, dest.with_suffix('.tmp'))
        dest.with_suffix('.tmp').replace(dest)
        row = dict(label=label, round=iteration, wall_s=elapsed, user_s=usage.ru_utime,
                   sys_s=usage.ru_stime, maxrss_kib=usage.ru_maxrss)
        with (out/'build.jsonl').open('a') as f:
            print(json.dumps(row),file=f)

if __name__ == '__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('base',type=pathlib.Path); parser.add_argument('cand',type=pathlib.Path)
    parser.add_argument('output',type=pathlib.Path); parser.add_argument('order',nargs='+',choices=['base','cand'])
    a=parser.parse_args()
    for i, label in enumerate(a.order):
        run(getattr(a,label).resolve(),label,i,a.output)
