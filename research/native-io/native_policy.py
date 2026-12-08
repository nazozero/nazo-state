"""Compare queue and wait policies in the actual service, using the same executable for each arm."""
import itertools
import os
from pathlib import Path
import random
import shutil
import subprocess as sp
import sys
import tempfile
from unittest.mock import patch

import single_owner_wait as wait
import run

sys.path.insert(0, str(Path(__file__).parent / "compio"))
from network153 import push_panel
from full153.session_control import checks


def policy(tree, path, old, new):
    p=tree/path
    s=p.read_text()
    if s.count(old)!=1: raise ValueError(path)
    p.write_text(s.replace(old,new))


def main(tmp, mode):
    tree=tmp/"tree"
    sp.run(["git","clone","-q","--shared","--no-checkout",str(run.ROOT),str(tree)],check=True)
    base = os.environ.get("NAZO_POLICY_BASE", wait.BASE)
    sp.run(["git","checkout","-q","--detach",base],cwd=tree,check=True)
    run.record(source=base)
    shutil.copyfile(run.ROOT/"research/native-io/probe.rs",tree/"examples/io_probe.rs")
    probe=run.build(tree,tmp/"target","embedded","probe")
    if mode=="ring":
        policy(tree,"crates/nazo-state-server/src/native_io/linux/ring.rs",
               "let driver = IoUring::new(depth)?;","""let mut builder = IoUring::builder();
        match std::env::var("NAZO_RING_POLICY").as_deref() {
            Ok("cooperative") => { builder.setup_single_issuer().setup_coop_taskrun().setup_taskrun_flag(); }
            Ok("deferred") => { builder.setup_single_issuer().setup_defer_taskrun().setup_taskrun_flag(); }
            _ => {}
        }
        let driver = builder.build(depth)?;""")
        server=run.build(tree,tmp/"target","server","ring-policy",features=("research-uring",))
        arms=("epoll","uring","cooperative","deferred","repeat")
        def measured(arm):
            label="epoll" if arm in ("epoll","repeat") else "uring"
            with patch.dict(os.environ,{"NAZO_RING_POLICY":arm}):
                if block==0:
                    run.controls(server,label,tmp)
                    if label=="uring":
                        check=sp.run(["cargo","test","-q","--release","--locked","--target-dir",str(tmp/"target"),
                                      "-p","nazo-state-server","--features","research-uring","readiness_rearm_cancel_and_slot_reuse","--","--ignored"],
                                      cwd=tree,text=True,capture_output=True,check=True)
                        assert "1 passed" in check.stdout
                with patch.object(run,"record",side_effect=lambda **fields: original(**dict(fields,version=arm))):
                    run.bench(server,label,probe,block)
                    if arm in ("epoll", "uring", "repeat"):
                        # Internal probes use descriptive labels. Force the backend for every child.
                        launch = run.launch
                        def on_backend(binary, unused_label, *args, **kwargs):
                            return launch(binary, label, *args, **kwargs)
                        with patch.object(run, "launch", side_effect=on_backend):
                            if block == 0 and arm != "repeat":
                                checks(server, arm)
                            push_panel(server, arm, block)
    else:
        policy(tree,"crates/nazo-state-server/src/reactor.rs","    let mut had_io = false;","""    let skip_idle = std::env::var_os("NAZO_STUDY_SKIP_IDLE").is_some();
    let mut had_io = false;""")
        policy(tree,"crates/nazo-state-server/src/reactor.rs","                32\n            };","                if skip_idle { 0 } else { 32 }\n            };")
        server=run.build(tree,tmp/"target","server","adaptive")
        arms=("current","skip","repeat")
        def measured(arm):
            with patch.dict(os.environ):
                if arm=="skip": os.environ["NAZO_STUDY_SKIP_IDLE"]="1"
                else: os.environ.pop("NAZO_STUDY_SKIP_IDLE",None)
                for depth,gap,count in wait.PANELS:
                    row=wait.measure(server,probe,"spin",depth,gap,count)
                    original(version=arm,round=block,mode="wait",depth=depth,pause_us=gap,**row)

    original=run.record
    rng=random.Random(900)
    order=list(arms)
    for block in range(6):
        if block%2==0: rng.shuffle(order)
        else: order.reverse()
        for arm in order: measured(arm)


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as t:
        main(Path(t),sys.argv[1])
