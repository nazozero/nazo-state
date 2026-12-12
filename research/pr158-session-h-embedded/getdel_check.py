"""No marker acknowledges until Sync returned or Write's explicit prefix was synced."""
import signal
import subprocess as sp
import sys
import tempfile

for arm in sys.argv[1:]:
    exe = f"bin/{arm}-check"
    print(arm, flush=True)
    sp.run([exe], check=True, timeout=30)
    for mode in ("write", "sync"):
        with tempfile.TemporaryDirectory() as tmp, sp.Popen(
            [exe, mode, tmp], stdout=sp.PIPE, text=True
        ) as worker:
            try:
                import selectors
                with selectors.DefaultSelector() as sel:
                    sel.register(worker.stdout, selectors.EVENT_READ)
                    assert sel.select(20), mode
                assert worker.stdout.readline() == "ack\n"
            finally:
                if worker.poll() is None:
                    worker.kill()
            assert worker.wait(5) == -signal.SIGKILL
            print(mode, "ACK -> SIGKILL", flush=True)
            sp.run([exe, "verify", tmp], check=True, timeout=20)
