"""Arguments BASE_WITH_ORIGINAL_GATE FINAL_SOURCE TARGET OUT, frozen tcp_checkpoint.py must be alongside.
Compile independent copies. Only in mode 'stale', inject the old epoch observed in the store-buffer litmus.
"""
import os,sys,shutil,subprocess,csv,tempfile
from pathlib import Path
base,final,target,out=map(lambda p:Path(p).resolve(),sys.argv[1:5])
here=Path(__file__).resolve().parent; out.mkdir(exist_ok=True)
def change(s,a,b):
    assert s.count(a)==1,a;return s.replace(a,b)
def build(arm,src):
    d=out/(arm+'-src')
    if d.exists():shutil.rmtree(d)
    d.mkdir()
    for n in ('src','crates'):shutil.copytree(src/n,d/n)
    for n in ('Cargo.toml','Cargo.lock','README.md','rust-toolchain.toml'):shutil.copyfile(src/n,d/n)
    p=d/'src/durable.rs'; s=p.read_text()
    a='let entered = self.checkpoint_capture.load(Ordering::Acquire);'
    b=a+"""
        let entered = if std::thread::current().name()==Some("cut-follower") {
            let stale = std::env::var("JOIN_MODE").as_deref()==Ok("stale");
            if let Some(dir)=std::env::var_os("JOIN_DIR") {std::fs::write(std::path::Path::new(&dir).join("enrolled"),[])?;}
            if stale {assert_eq!(entered,1);entered-1} else {entered}
        } else {entered};
        if let Some(path) = std::env::var_os("CUT_ENTERS") {
            use std::io::Write;
            std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(b"x")?;
        }
"""
    s=change(s,a,b)
    a='let next = self\n                    .checkpoint_capture'
    s=change(s,a,'''
                if let Some(dir)=std::env::var_os("JOIN_DIR") {
                    let path=std::path::Path::new(&dir);
                    std::fs::OpenOptions::new().append(true).create(true).open(path.join("images"))?.write_all(b"x")?;
                    if std::thread::current().name()==Some("cut-primary") {
                        std::fs::write(path.join("capturing"),[])?;
                        while !path.join("advance").exists() {std::thread::yield_now();}
                    }
                }
                '''+a)
    a='Ok((output.bytes, output.crc.finalize()))'
    s=change(s,a,'''if std::thread::current().name()==Some("cut-primary")
                    && let Some(dir)=std::env::var_os("JOIN_DIR") {
                    let path=std::path::Path::new(&dir);
                    std::fs::write(path.join("marked"),[])?;
                    while !path.join("publish").exists() {std::thread::yield_now();}
                }
                '''+a)
    p.write_text(s)
    (d/'examples').mkdir();shutil.copyfile(here/'cut_join.rs',d/'examples/cut_join.rs')
    env=dict(os.environ,CARGO_TARGET_DIR=str(target))
    if arm in ['old','final']:
        subprocess.run(['cargo','build','--locked','--release','--example','cut_join','--features','fixed-clock'],env=env,cwd=d,check=True)
        shutil.copy(target/'release/examples/cut_join',out/(arm+'-native'))
    if arm in ['historical','final']:
        subprocess.run(['cargo','build','--locked','--release','-p','nazo-state-server'],env=env,cwd=d,check=True)
        shutil.copy(target/'release/nazo-state-server',out/(arm+'-tcp'))
if __name__=='__main__':
    arm=sys.argv[5];build(arm,base if arm!='final' else final)
    if arm=='historical':sys.exit(0)
    with (out/(arm+'-cases.csv')).open('w') as f:
        print('mode,images,encoded_finite',file=f)
        for case in ['live','early','late','stale','cross']:
            with tempfile.TemporaryDirectory(dir=out) as d:
                result=subprocess.check_output([out/(arm+'-native')],env=dict(os.environ,JOIN_DIR=d,JOIN_MODE=case),text=True).strip()
                print(result,file=f,flush=True)
                one=case=='live' or (arm=='old' and case in ['early','stale'])
                assert result==f"{case},{1 if one else 2},{str(one).lower()}",result
