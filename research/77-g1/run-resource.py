"""Write and reopen in separate processes so incidental locks cannot cross the restart."""
import subprocess,sys,tempfile
from pathlib import Path
binary,root=map(Path,sys.argv[1:])
for mode in ["batch","reuse","renew","checkpoint"]:
    with tempfile.TemporaryDirectory(dir=root) as t:
        for step in [mode,"lease","open"]:
            p=subprocess.run([binary,step,str(Path(t).resolve())],capture_output=True,text=True)
            print(f"{mode} {step} exit={p.returncode}\n{p.stdout}{p.stderr}",end="")
            failed=mode=="renew" and step=="open"
            assert p.returncode==(3 if failed else 0)
            if step=="open":
                assert "construct loser" not in p.stdout
                if failed:
                    assert "WouldBlock" in p.stderr and "InvalidData" in p.stderr
                    assert p.stdout.count("construct first")==2
                elif mode=="reuse":
                    assert "open both second first" in p.stdout and p.stdout.count("construct first")==2
                else:
                    assert "open both first second" in p.stdout and p.stdout.count("construct first")==1
