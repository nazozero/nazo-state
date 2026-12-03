import argparse
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument("driver", type=Path)
p.add_argument("interposer", type=Path)
a = p.parse_args()
driver = str(a.driver.resolve())
interposer = str(a.interposer.resolve())


def verify(*args):
    subprocess.run([driver, *args], check=True, stdout=subprocess.PIPE, timeout=25)


def line(p):
    assert select.select([p.stdout], [], [], 20)[0]
    msg = p.stdout.readline().decode().strip()
    assert msg, p.poll()
    return msg


def log(case, **kw):
    print(json.dumps(dict(case=case, **kw), sort_keys=True), flush=True)


with tempfile.TemporaryDirectory(prefix="nazo-concurrent-restore-") as tmp:
    rt = Path(tmp)
    live, archive = rt / "live", rt / "archive"
    env = dict(os.environ, LD_PRELOAD=interposer, CHECKPOINT_PIN_FILE=str(archive / "image.1/shard-0/manifest"),
               CHECKPOINT_PIN_READY=str(rt / "ready"), CHECKPOINT_PIN_RESUME=str(rt / "resume"))
    w = subprocess.Popen([driver, "session", live, archive], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0)
    assert line(w) == "OPEN"
    for cmd in ["rotate 10", "set 1", "rotate-during-save"]:
        w.stdin.write((cmd + "\n").encode())
        out = line(w)
        assert out.startswith("SAVED ") if cmd == "rotate-during-save" else out == "OK " + cmd
    w.stdin.write(b"quit\n")
    assert w.wait(timeout=10) == 0
    verify("check", rt / "recovered", archive, "1", "10")
    verify("read-live", live, archive, "21", "21")
    log("two_live_rotations_during_pinned_file_copy", archive_tag=1, live_tag=21)

    fresh = rt / "restored-for-use"
    new_archive = rt / "second-archive"
    verify("restore-continue", fresh, archive, "1", "10", new_archive)
    verify("check", rt / "restored-again", new_archive, "31", "31")
    log("restored_handle_rotates_and_saves_to_new_checkpoint", tag=31)

    for stage in ("before", "after"):
        destination = rt / ("restore-" + stage)
        env = dict(os.environ, LD_PRELOAD=interposer, CHECKPOINT_FAULT_STAGE=stage,
                   CHECKPOINT_FAULT_SELECTOR=str(destination))
        child = subprocess.Popen([driver, "check", destination, archive, "1", "10"], env=env,
                                 stdout=subprocess.PIPE, bufsize=0)
        assert line(child) == stage.upper()
        assert destination.exists() == (stage == "after")
        child.kill()
        assert child.wait(timeout=10) == -signal.SIGKILL
        if stage == "after":
            verify("read-live", destination, archive, "1", "10")
        else:
            assert not destination.exists()
            verify("check", destination, archive, "1", "10")
        log("kill_during_restored_directory_publication", stage=stage, signal="SIGKILL",
            target_at_kill="complete" if stage == "after" else "absent")

    destination = rt / "normal-wins"
    env = dict(os.environ, LD_PRELOAD=interposer, CHECKPOINT_FAULT_STAGE="before",
               CHECKPOINT_FAULT_SELECTOR=str(destination))
    child = subprocess.Popen([driver, "check", destination, archive, "1", "10"], env=env,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
    assert line(child) == "BEFORE" and not destination.exists()
    verify("empty", destination, archive)
    marker = destination.stat().st_ino
    child.send_signal(signal.SIGCONT)
    assert child.wait(timeout=10) != 0
    assert destination.stat().st_ino == marker
    verify("empty", destination, archive)
    log("normal_open_competes_with_restored_directory_install", winner="normal-open", winner_preserved=True)
