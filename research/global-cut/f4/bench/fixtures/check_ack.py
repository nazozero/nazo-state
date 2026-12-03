from pathlib import Path
import json,os,subprocess,sys,tempfile
out=Path(sys.argv[1]).resolve()
for arm in ('aof_fence','f4os','f4local'):
    for action in (['return','fence'] if arm!='f4local' else ['fence']):
        for size in (64,4096):
            with tempfile.TemporaryDirectory() as d:
                exe=out/('ack-'+arm)
                env=dict(os.environ,PANEL_ROTATION_BYTES=str(2**40))
                child=subprocess.Popen([exe,action,d,str(size)],env=env,stdout=subprocess.PIPE,text=True)
                assert child.stdout.readline().strip()=='RETURNED'
                child.kill()
                assert child.wait()==-9
                v=subprocess.run([exe,'verify',d,str(size)],env=env,capture_output=True,text=True,check=True)
                assert v.stdout.strip()=='256'
                print(json.dumps(dict(arm=arm,action=action,bytes=size,verified=256)))
