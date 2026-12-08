"""Attribute the new main's ordinary TCP costs independently of native socket backend selection."""
from pathlib import Path
import random, shutil, subprocess as sp, sys, tempfile
import run
sys.path.insert(0,str(Path(__file__).with_name('compio')))
from network153 import MAIN,push_panel

def replace(path,old,new):
    s=path.read_text();assert s.count(old)==1,(path,old);path.write_text(s.replace(old,new))

def main(tmp):
    tree=tmp/'source'
    sp.run(['git','clone','-q','--shared','--no-checkout',str(run.ROOT),str(tree)],check=True)
    mainrs=tree/'crates/nazo-state-server/src/main.rs'
    session=mainrs.with_name('session.rs')
    exes={}
    for arm in ('main','inline','no-session','no-namespace'):
        sp.run(['git','checkout','-q','--force','--detach',MAIN],cwd=tree,check=True)
        if arm=='main':
            shutil.copyfile(run.ROOT/'research/native-io/probe.rs',tree/'examples/io_probe.rs')
            probe=run.build(tree,tmp/'target','embedded','client')
        if arm=='no-session':
            replace(mainrs,'let control = self.session.command(args, &mut self.tx, delivery, slot)?;','let control = false;')
        if arm=='no-namespace':
            replace(mainrs,'''let database = database::Database::new(db, self.session.db);
                        execute_with_reply(&database,''','''execute_with_reply(db,''')
        if arm=='inline':
            src=session.read_text()
            a=src.index('    pub(super) fn command(');b=src.index('        if self.sub.is_none()',a)
            c=src.index('        if v == RespVersion::Resp2 && self.subscribed()',b)
            head=src[a:b];sig=head[:head.index('        let verb')]
            split='    #[inline]\n'+sig+'        let verb = a.at(0);\n'+src[b:c]+'        self.dispatch(a,out,delivery,slot)\n    }\n'+head.replace('pub(super) fn command','fn dispatch')
            session.write_text(src[:a]+split+src[c:])
        binary=run.build(tree,tmp/'target','server',arm)
        dest=tmp/(arm+run.EXE);shutil.copy2(binary,dest);exes[arm]=dest
        if arm=='inline':
            sp.run(['cargo','test','--release','--locked','--target-dir',str(tmp/'target'),'-p','nazo-state-server','--test','tcp','--','--test-threads=1'],cwd=tree,check=True)
    exes['repeat']=exes['main'];order=list(exes);rng=random.Random(153979)
    run.record(source=MAIN,repeat_is='main',diagnostic_only=['no-session','no-namespace'])
    for block in range(8):
        if block%2==0:rng.shuffle(order)
        else:order.reverse()
        for arm in order:
            run.bench(exes[arm],arm,probe,block)
            if arm in ('main','repeat','inline'):push_panel(exes[arm],arm,block)

if __name__=='__main__':
    with tempfile.TemporaryDirectory() as temp:main(Path(temp))
