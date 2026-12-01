#!/usr/bin/env python3
"""The inherited 11 admission controls, now explicitly through the Sync reactor.
Build preload from round79/admission79.c; restrict MOD injection to EPOLLOUT
with the reproducible source replacement in README so control PING is not its target.
"""
import fcntl,runpy,sys
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round79'))
import regress79
original=regress79.server
def sync_server(*args,**kwargs):
    kwargs['sync']=True
    return original(*args,**kwargs)
regress79.server=sync_server
with open('/tmp/nazo-state-round5-timing.lock','a') as lock:
    fcntl.flock(lock,fcntl.LOCK_EX)
    runpy.run_path(str(Path(__file__).resolve().parent.parent/'round79/admission79.py'),run_name='__main__')
