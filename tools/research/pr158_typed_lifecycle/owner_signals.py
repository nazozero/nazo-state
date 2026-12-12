"""Pending-only cancellation at owned-handle safe points; old files unchanged.

The two narrow adapters retain the original command/stage contracts. Signals
never raise asynchronously, including inside Popen or cleanup. A waitable leader
keeps the owned process-group identity until its final group signal is sent.
"""
import ctypes
import os
import shutil
import signal
import subprocess
import time


def subreaper(value=None):
    """Linux owner scope; adopted descendants are reaped only by owned PGID."""
    libc=ctypes.CDLL(None,use_errno=True)
    previous=ctypes.c_int()
    if libc.prctl(37,ctypes.byref(previous),0,0,0) != 0:
        raise OSError(ctypes.get_errno(),'PR_GET_CHILD_SUBREAPER failed')
    if value is not None and libc.prctl(36,int(value),0,0,0) != 0:
        raise OSError(ctypes.get_errno(),'PR_SET_CHILD_SUBREAPER failed')
    return previous.value


class Guard:
    def __init__(self):
        self.first = None
        self.pending = False
        self.delivered = False
        self.repeats = 0

    def __enter__(self):
        self.previous_subreaper = subreaper(True)
        self.previous = {sig:signal.getsignal(sig) for sig in (signal.SIGINT,signal.SIGTERM)}
        for sig in self.previous:
            signal.signal(sig,self._signal)
        return self

    def __exit__(self,kind,value,traceback):
        try:
            if kind is None:
                self.deliver()
        finally:
            for sig,handler in self.previous.items():
                signal.signal(sig,handler)
            subreaper(self.previous_subreaper)

    def _signal(self,signum,frame):
        if self.first is not None:
            self.repeats += 1
            return
        self.first, self.pending = signum, True

    def deliver(self):
        if self.pending:
            self.pending, self.delivered = False, True
            raise InterruptedError('owner received '+signal.Signals(self.first).name)

    def snapshot(self):
        return dict(first_signal=signal.Signals(self.first).name if self.first else None,
                    delivered=self.delivered,pending=self.pending,repeated_signals_absorbed=self.repeats,
                    delivery_policy='pending-only; owned-handle wait safe points',
                    descendant_reaping='scoped subreaper; only waitpid(-owned_pgid)')


def checkpoint(guard,execution,save):
    """Saving a receipt is never a cancellation delivery point."""
    execution['owner_interruptions'] = guard.snapshot()
    save()


def group_absent(group,seconds=3):
    if group is None:
        return True
    end = time.monotonic()+seconds
    while True:
        try:
            os.killpg(group,0)
        except ProcessLookupError:
            return True
        except PermissionError:
            return False
        if time.monotonic() >= end:
            return False
        time.sleep(.01)


def reap_group(group,seconds=3):
    """Called after retained leader's last group signal and its actual wait."""
    reaped=[]
    end=time.monotonic()+seconds
    while True:
        while True:
            try:
                pid,status=os.waitpid(-group,os.WNOHANG)
            except ChildProcessError:
                break
            if pid==0:
                break
            reaped.append(dict(pid=pid,status=status))
        if group_absent(group,0):
            return True,reaped
        if time.monotonic()>=end:
            return False,reaped
        time.sleep(.01)


def wait_observed(child,timeout,guard=None):
    """Observe exit without releasing the leader PID used to own its group."""
    end = time.monotonic()+timeout
    while True:
        if guard is not None:
            guard.deliver()  # Caller owns child and its finally can clean up.
        result = os.waitid(os.P_PID,child.pid,os.WEXITED | os.WNOWAIT | os.WNOHANG)
        if result is not None:
            return result.si_status if result.si_code == os.CLD_EXITED else -result.si_status
        remaining = end-time.monotonic()
        if remaining <= 0:
            raise subprocess.TimeoutExpired(child.args,timeout)
        time.sleep(min(.01,remaining))


def signal_owned(child,sig):
    # No poll()/wait() has reaped the leader. This asserts it remains our child
    # before using the group number, including when the leader exited already.
    os.waitid(os.P_PID,child.pid,os.WEXITED | os.WNOWAIT | os.WNOHANG)
    try:
        os.killpg(child.pid,sig)
    except ProcessLookupError:
        pass


def run_owned(guard,command,cwd,private,checkpoint,execution,deadline):
    """Original owned contract with pending-safe waits and retained leader ID."""
    stage = dict(command=command,complete=False,spawn_attempted=False,owned_group=None,
                 exit_code=None,timed_out=False,interruption=None,signals=[],waited=False,
                 quiescent=False,started_unix=time.time())
    execution['runner'] = stage
    checkpoint()
    child = None
    try:
        with (private/'runner.stdout.log').open('x') as stdout,(private/'runner.stderr.log').open('x') as stderr:
            stage['spawn_attempted'] = True
            checkpoint()
            try:
                guard.deliver()  # No unpublished child exists yet.
                child = subprocess.Popen(command,cwd=cwd,stdout=stdout,stderr=stderr,start_new_session=True)
                stage['owned_group'] = child.pid
                checkpoint()
                wait_observed(child,max(.01,deadline-time.monotonic()),guard)
            except subprocess.TimeoutExpired:
                stage['timed_out'] = True
                raise
            except BaseException as error:
                stage['interruption'] = dict(type=type(error).__name__,message=str(error))
                raise
            finally:
                if child is not None:
                    for sig,seconds in ((signal.SIGINT,30),(signal.SIGTERM,30),(signal.SIGKILL,5)):
                        result = os.waitid(os.P_PID,child.pid,os.WEXITED | os.WNOWAIT | os.WNOHANG)
                        if result is not None:
                            # The retained leader protects the group ID while
                            # any leftover descendants receive the final kill.
                            stage['retained_leader_final_signal'] = dict(signal='SIGKILL',sent_unix=time.time())
                            signal_owned(child,signal.SIGKILL)
                            break
                        stage['signals'].append(dict(signal=sig.name,sent_unix=time.time()))
                        signal_owned(child,sig)
                        try:
                            wait_observed(child,seconds)  # Cleanup never delivers.
                            stage['retained_leader_final_signal'] = dict(signal='SIGKILL',sent_unix=time.time())
                            signal_owned(child,signal.SIGKILL)
                            break
                        except subprocess.TimeoutExpired:
                            continue
                    child.wait()
                    stage['waited'] = True
                    stage['quiescent'],stage['adopted_group_children_reaped'] = reap_group(child.pid)
                    stage['exit_code'] = child.returncode
                    stage['leader_identity_held_until_group_signal'] = True
    finally:
        stage['ended_unix'] = time.time()
        stage['cleanup_scope'] = ('Only this owned process group; no nested sessions. The waitable leader '
                                  'retains group identity through final signaling; after reap, only absence is checked.')
        stage['complete'] = (stage['exit_code'] == 0 and not stage['timed_out']
                             and stage['interruption'] is None and stage['quiescent'] and not guard.pending
                             and not stage.get('adopted_group_children_reaped'))
        checkpoint()
    guard.deliver()  # A signal during cleanup is reported only after cleanup.
    if not stage['complete']:
        raise ValueError('runner did not complete cleanly and quiescently')


def command(self,guard,framework,label,argv,cwd=None,env=None,timeout=None,cpus=None):
    """Minimal adapter for original framework.py:302-352; no compiler flag change."""
    argv = [str(value) for value in argv]
    if self.measuring and (argv[0] in ('cargo','rustc') or argv[0] == getattr(self,'compiler',None)):
        raise RuntimeError('compiler execution after measurement started is forbidden')
    self.sequence += 1
    base = self.output/'commands'/f'{self.sequence:03}-{label}'
    base.parent.mkdir(exist_ok=True)
    record = dict(command=argv,cwd=str(cwd or framework.ROOT),started_utc=framework.utc(),environment=self.environment,
                  cpus=cpus or sorted(os.sched_getaffinity(0)),affinity_explicit=cpus is not None,timeout=False)
    if env is not None:
        record['command_environment'] = {key:env.get(key) for key in ('NAZO_SERVER_UNDER_TEST','NAZO_TEST_DATA_ROOT')}
    launch = argv
    compiling = label.startswith('cargo-') or (argv[0] == getattr(self,'compiler',None) and '-o' in argv)
    if compiling:
        record['memory_before'] = framework.memory_limits()
        timer = shutil.which('time')
        if timer:
            launch = [timer,'-v','-o',str(base.with_suffix('.resources')),'--',*argv]
            record['launch_command'] = launch
        else:
            record['resource_timer'] = 'unavailable; cgroup counters retained'
    framework.write_json(base.with_suffix('.json'),record)
    started,child = time.monotonic(),None
    try:
        with base.with_suffix('.stdout').open('wb') as stdout,base.with_suffix('.stderr').open('wb') as stderr:
            guard.deliver()
            child = subprocess.Popen(launch,cwd=cwd or framework.ROOT,env=env or self.env,
                stdout=stdout,stderr=stderr,start_new_session=True,
                preexec_fn=(lambda:os.sched_setaffinity(0,cpus)) if cpus else None)
            record['exit'] = wait_observed(child,min(self.remaining(),timeout or self.remaining()),guard)
            if record['exit']:
                raise RuntimeError(f'{label} failed ({record["exit"]}); see {base}')
    except subprocess.TimeoutExpired as error:
        record['timeout'] = True
        raise framework.BudgetExpired(f'{label} timed out; see {base}') from error
    finally:
        if child is not None:
            signal_owned(child,signal.SIGKILL)
            child.wait()
        quiet,reaped = reap_group(child.pid) if child else (True,[])
        record.update(finished_utc=framework.utc(),seconds=time.monotonic()-started,
                      exit=child.returncode if child else None,owned_group=child.pid if child else None,
                      quiescent=quiet,leader_identity_held_until_group_signal=child is not None,
                      adopted_group_children_reaped=reaped,
                      owner_interruptions=guard.snapshot())
        if compiling:
            record['memory_after'] = framework.memory_limits()
        for suffix in ('stdout','stderr','resources'):
            path = base.with_suffix('.'+suffix)
            if path.exists():
                record[suffix] = dict(path=str(path.relative_to(self.output)),bytes=path.stat().st_size,sha256=framework.digest(path))
        framework.write_json(base.with_suffix('.json'),record)
        if not quiet:
            raise RuntimeError('owned command group did not become quiescent; no later build is eligible')
        if reaped:
            raise RuntimeError('command leader left descendants; group reaped, no later build is eligible')
    guard.deliver()
    return base.with_suffix('.stdout')
