"""Unchanged owned process-group supervision from bootstrap CI R2."""
import os
import signal
import subprocess
import time


def require(value, message):
    if not value:
        raise ValueError(message)


def group_exists(group):
    try:
        os.killpg(group, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def wait_absent(group, seconds=3):
    end = time.monotonic() + seconds
    while group_exists(group) and time.monotonic() < end:
        time.sleep(0.05)
    return not group_exists(group)


def run_owned(command, cwd, private, checkpoint, execution, deadline):
    """The versioned runner/launcher and exact R3 drivers do not start nested sessions."""
    stage = dict(command=command, complete=False, spawn_attempted=False, owned_group=None,
                 exit_code=None, timed_out=False, interruption=None, signals=[], waited=False,
                 quiescent=False, started_unix=time.time())
    execution['runner'] = stage
    checkpoint()
    child = None
    try:
        with (private / 'runner.stdout.log').open('x') as stdout, (private / 'runner.stderr.log').open('x') as stderr:
            stage['spawn_attempted'] = True
            checkpoint()
            try:
                child = subprocess.Popen(command, cwd=cwd, stdout=stdout, stderr=stderr,
                                         start_new_session=True)
                stage['owned_group'] = child.pid
                checkpoint()
                child.wait(timeout=max(0.01, deadline - time.monotonic()))
            except subprocess.TimeoutExpired:
                stage['timed_out'] = True
                raise
            except BaseException as error:
                stage['interruption'] = dict(type=type(error).__name__, message=str(error))
                raise
            finally:
                if child is not None:
                    for sig, seconds in ((signal.SIGINT, 30), (signal.SIGTERM, 30), (signal.SIGKILL, 5)):
                        # Never signal a previously reaped PID/PG number.
                        if child.poll() is not None:
                            break
                        stage['signals'].append(dict(signal=sig.name, sent_unix=time.time()))
                        try:
                            os.killpg(child.pid, sig)
                        except ProcessLookupError:
                            pass
                        try:
                            child.wait(timeout=seconds)
                        except subprocess.TimeoutExpired:
                            continue
                    if child.poll() is not None:
                        child.wait()
                        stage['waited'] = True
                        stage['quiescent'] = wait_absent(child.pid)
                    stage['exit_code'] = child.returncode
    finally:
        stage['ended_unix'] = time.time()
        stage['cleanup_scope'] = ('Only this runner process group. The pinned runner and explicit-budget server helper '
                                  'have no nested setsid/session creation. After reap, only absence is checked.')
        stage['complete'] = (stage['exit_code'] == 0 and not stage['timed_out']
                             and stage['interruption'] is None and stage['quiescent'])
        checkpoint()
    require(stage['complete'], 'runner did not complete cleanly and quiescently')
