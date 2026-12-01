"""Transplant only the unwind regression from the retained tree into its parent."""
from pathlib import Path
import shutil,subprocess,sys,os,tempfile
stage=Path(sys.argv[1]); new=Path(sys.argv[2]).read_text()
tag=new.index('    #[test]\n    fn persistence_unwind')
end=new.index('    #[test]',tag+9)
with tempfile.TemporaryDirectory(dir=stage) as temp:
    root=Path(temp)/'control'
    shutil.copytree(stage/'new',root)
    p=root/'src/store.rs';old=p.read_text()
    pos=old.index('    #[test]\n    fn rejected_transaction_unlocks')
    p.write_text(old[:pos]+new[tag:end]+old[pos:])
    p=subprocess.run(['cargo','test','--quiet','--lib','--features','persistence','persistence_unwind_unlocks_before_dropping_staged_objects'],cwd=root,env={**os.environ,'CARGO_TARGET_DIR':temp+'/target'},capture_output=True,text=True)
    assert p.returncode==101 and 'left: 0' in p.stdout and 'right: 4' in p.stdout,(p.returncode,p.stdout,p.stderr)
    print('b3a11b7 parent, identical test: failed as expected; observed 0/4 staged drops after unlock')
