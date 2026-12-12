"""Short Python-only cancellation controls; no product or real ELF is used."""
import ctypes
import fcntl
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest

import owner_signals


def until(predicate, seconds=7):
    end = time.monotonic()+seconds
    while not predicate():
        if time.monotonic() >= end:
            raise TimeoutError('controlled process boundary did not arrive')
        time.sleep(.01)


def probe(root, mode):
    import study
    root = Path(root)
    guard = owner_signals.Guard()
    original_handler=guard._signal
    def observed_signal(signum,frame):
        original_handler(signum,frame)
        (root/'first-recorded').write_text(str(guard.first))
    guard._signal=observed_signal
    execution = {}
    command_state = SimpleNamespace(output=root,measuring=False,sequence=0,
        environment={},env=os.environ.copy(),remaining=lambda:15)
    child_code = '''import os,signal,sys,time
from pathlib import Path
p=Path(sys.argv[1])
def finish(sig,frame):
    (p/'child-cleanup').touch()
    end=time.monotonic()+6
    while not (p/'cleanup-release').exists() and time.monotonic()<end: time.sleep(.01)
    raise SystemExit(0)
signal.signal(signal.SIGINT,finish)
(p/'child-ready').write_text(str(os.getpid()))
while True: signal.pause()
'''
    if mode == 'stock-descendant':
        child_code = '''import os,signal,sys,time
from pathlib import Path
p=Path(sys.argv[1])
pid=os.fork()
if pid==0:
    (p/'descendant').write_text(str(os.getpid()))
    while True: signal.pause()
while not (p/'descendant').exists(): time.sleep(.01)
'''
    original_popen = subprocess.Popen
    def publishing(*args,**kwargs):
        child = original_popen(*args,**kwargs)
        (root/'spawned').write_text(str(child.pid))
        if 'constructor' in mode:
            until(lambda:(root/'publication-release').exists())
        return child
    subprocess.Popen = publishing  # Test-only real fork/handle-publication gate.
    original_signal = owner_signals.signal_owned
    def cleanup_gate(child,sig):
        if mode in ('stock-ready','stock-timeout') and not (root/'cleanup-entered').exists():
            (root/'cleanup-entered').touch()
            until(lambda:(root/'cleanup-release').exists())
        return original_signal(child,sig)
    owner_signals.signal_owned = cleanup_gate
    report = {'subreaper_before':owner_signals.subreaper()}
    with (root/'lock').open('a+') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        (root/'lock-held').touch()
        try:
            with guard:
                argv=[sys.executable,'-B','-c',child_code,str(root)]
                if mode.startswith('owned'):
                    checkpoint=lambda:owner_signals.checkpoint(guard,execution,
                        lambda:study.save(root/'execution.json',execution))
                    owner_signals.run_owned(guard,argv,root,root,checkpoint,execution,time.monotonic()+15)
                else:
                    owner_signals.command(command_state,guard,study.framework,'python-control',argv,cwd=root,
                                          timeout=.08 if mode=='stock-timeout' else 15)
        except BaseException as error:
            report['error'] = dict(type=type(error).__name__,message=str(error))
        report.update(signals=guard.snapshot(),execution=execution,
                      subreaper_after=owner_signals.subreaper(),
                      signal_handlers_restored=all(signal.getsignal(sig)==handler for sig,handler in guard.previous.items()))
        path=root/'commands/001-python-control.json'
        if path.exists(): report['command']=json.loads(path.read_text())
        (root/'result.json').write_text(json.dumps(report,sort_keys=True))
    return 1 if report.get('error') else 0


class CancellationControls(unittest.TestCase):
    def lock_held(self,path):
        with path.open('a+') as stream:
            try:
                fcntl.flock(stream,fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return True
            return False

    def run_control(self,mode,first=signal.SIGTERM):
        # A test-only outer subreaper ensures even a failing production adapter
        # cannot leave this control's orphan zombie behind. It does not reap
        # until the owner has recorded its own quiescence result and exited.
        libc=ctypes.CDLL(None,use_errno=True)
        previous=ctypes.c_int()
        self.assertEqual(libc.prctl(37,ctypes.byref(previous),0,0,0),0)
        self.assertEqual(libc.prctl(36,1,0,0,0),0)
        with tempfile.TemporaryDirectory(prefix='pr158-signals-') as raw:
            root=Path(raw)
            outer=subprocess.Popen([sys.executable,'-B',__file__,'--probe',str(root),mode],
                stdout=subprocess.DEVNULL,stderr=subprocess.PIPE,text=True,start_new_session=True)
            group=None
            try:
                until(lambda:(root/'spawned').exists())
                group=int((root/'spawned').read_text())
                self.assertTrue(self.lock_held(root/'lock'))
                if mode=='stock-descendant':
                    pass
                elif mode=='stock-timeout':
                    until(lambda:(root/'cleanup-entered').exists())
                    os.kill(outer.pid,first)
                    until(lambda:(root/'first-recorded').exists())
                    os.kill(outer.pid,signal.SIGINT if first==signal.SIGTERM else signal.SIGTERM)
                    self.assertTrue(self.lock_held(root/'lock'))
                    (root/'cleanup-release').touch()
                elif 'constructor' in mode:
                    os.kill(outer.pid,first)
                    until(lambda:(root/'first-recorded').exists())
                    os.kill(outer.pid,signal.SIGINT if first==signal.SIGTERM else signal.SIGTERM)
                    self.assertTrue(self.lock_held(root/'lock'))
                    (root/'cleanup-release').touch()
                    (root/'publication-release').touch()
                else:
                    until(lambda:(root/'child-ready').exists())
                    os.kill(outer.pid,first)
                    marker='child-cleanup' if mode.startswith('owned') else 'cleanup-entered'
                    until(lambda:(root/marker).exists())
                    os.kill(outer.pid,signal.SIGINT if first==signal.SIGTERM else signal.SIGTERM)
                    self.assertTrue(self.lock_held(root/'lock'))
                    (root/'cleanup-release').touch()
                _,stderr=outer.communicate(timeout=10)
                self.assertTrue((root/'result.json').exists(),stderr[-1500:])
                report=json.loads((root/'result.json').read_text())
                self.assertEqual(report['subreaper_before'],report['subreaper_after'])
                self.assertTrue(report['signal_handlers_restored'])
                state=report['execution'].get('runner',{}) if mode.startswith('owned') else report.get('command',{})
                self.assertTrue(state.get('quiescent'),json.dumps(report,sort_keys=True))
                self.assertTrue(owner_signals.group_absent(group,0))
                self.assertFalse(self.lock_held(root/'lock'))
                if mode!='stock-descendant':
                    self.assertNotEqual(outer.returncode,0)
                    self.assertEqual(report['signals']['first_signal'],first.name)
                    self.assertGreaterEqual(report['signals']['repeated_signals_absorbed'],1)
                else:
                    self.assertNotEqual(outer.returncode,0)
                    self.assertEqual(len(state['adopted_group_children_reaped']),1)
                    self.assertIn('leader left descendants',report['error']['message'])
                return report
            finally:
                for name in ('publication-release','cleanup-release'):
                    (root/name).touch()
                if outer.poll() is None:
                    os.killpg(outer.pid,signal.SIGKILL)
                outer.wait()
                if outer.stderr is not None: outer.stderr.close()
                if group is not None:
                    # Failure cleanup may signal only a still-waitable adopted
                    # member. Never act on a formerly reaped group number.
                    for name in ('spawned','descendant'):
                        if not (root/name).exists(): continue
                        member=int((root/name).read_text())
                        try:
                            os.waitid(os.P_PID,member,os.WEXITED | os.WNOWAIT | os.WNOHANG)
                            if os.getpgid(member)==group:
                                os.killpg(group,signal.SIGKILL)
                                break
                        except (ChildProcessError,ProcessLookupError):
                            pass
                    end=time.monotonic()+3
                    while time.monotonic()<end:
                        try:
                            pid,_=os.waitpid(-group,os.WNOHANG)
                            if pid==0: time.sleep(.01)
                        except ChildProcessError:
                            break
                self.assertEqual(libc.prctl(36,previous.value,0,0,0),0)

    def test_owned_ready_term_and_interrupt(self):
        for first in (signal.SIGTERM,signal.SIGINT):
            with self.subTest(first=first): self.run_control('owned-ready',first)

    def test_owned_unpublished_real_handle(self):
        self.run_control('owned-constructor')

    def test_stock_ready_and_unpublished_real_handle(self):
        for mode in ('stock-ready','stock-constructor'):
            with self.subTest(mode=mode): self.run_control(mode)

    def test_timeout_cleanup_first_signal_cannot_skip_reap(self):
        report=self.run_control('stock-timeout')
        self.assertTrue(report['command']['timeout'])
        self.assertEqual(report['error']['type'],'BudgetExpired')

    def test_exited_leader_does_not_leave_live_descendant(self):
        self.run_control('stock-descendant')


if __name__=='__main__':
    if len(sys.argv)>1 and sys.argv[1]=='--probe':
        raise SystemExit(probe(sys.argv[2],sys.argv[3]))
    unittest.main()
