"""Independent Linux process-kill, rotation and selected-file checks for explicit checkpoints."""
import argparse
import ast
import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import signal
import subprocess
import tempfile

parser = argparse.ArgumentParser()
parser.add_argument("driver", type=Path)
parser.add_argument("interposer", type=Path)
args = parser.parse_args()
driver = str(args.driver.resolve())
interposer = str(args.interposer.resolve())


def record(case, **fields):
    print(json.dumps(dict(case=case, **fields), sort_keys=True), flush=True)


def archive_bytes(root):
    return {
        str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in root.rglob("*") if p.is_file()
    }


class Writer:
    def __init__(self, live, archive, stage=None):
        env = os.environ.copy()
        if stage:
            env.update(LD_PRELOAD=interposer, CHECKPOINT_FAULT_STAGE=stage,
                       CHECKPOINT_FAULT_SELECTOR=str(archive / "epoch.root"))
        self.child = subprocess.Popen([driver, "session", live, archive], stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE, bufsize=0, env=env)
        assert self.line() == "OPEN"

    def line(self):
        if not select.select([self.child.stdout], [], [], 20)[0]:
            self.kill()
            raise TimeoutError("driver produced no response")
        line = self.child.stdout.readline().decode().strip()
        assert line, f"driver closed output (exit {self.child.poll()})"
        return line

    def send(self, command):
        self.child.stdin.write((command + "\n").encode())

    def do(self, command):
        self.send(command)
        line = self.line()
        assert line == "OK " + command, (command, line)

    def save(self):
        self.send("save")
        line = self.line()
        assert line.startswith("SAVED "), line
        cut = ast.literal_eval(line.split(" ", 1)[1])
        assert len(cut) == 2 and all(n > 0 for n in cut), cut
        return cut

    def end(self):
        self.send("quit")
        assert self.child.wait(timeout=20) == 0

    def kill(self):
        self.child.kill()
        assert self.child.wait(timeout=20) == -signal.SIGKILL


def read(live, archive, tag, pad):
    subprocess.run([driver, "check", live, archive, str(tag), str(pad)], check=True, timeout=20)


def reject(live, archive):
    run = subprocess.run([driver, "reject", live, archive], check=True, timeout=20, capture_output=True)
    msg = run.stdout.decode().strip()
    assert msg.startswith("REJECTED "), msg
    return msg


def selected_slot(old_tree, new_tree):
    changed = {Path(p).parts[0] for p, digest in new_tree.items()
               if p.startswith("image.") and old_tree.get(p) != digest}
    assert len(changed) == 1, changed
    return changed.pop()


with tempfile.TemporaryDirectory(prefix="nazo-checkpoint-fault-") as tmp:
    root = Path(tmp)
    live, archive = root / "live", root / "archive"
    writer = Writer(live, archive)
    previous_cut = [0, 0]
    previous_slot = None
    for tag in range(3):
        writer.do(f"rotate {10 + tag}")
        writer.do(f"set {tag}")
        old_tree = archive_bytes(archive)
        cut = writer.save()
        assert all(x > y for x, y in zip(cut, previous_cut))
        previous_cut = cut
        tree = archive_bytes(archive)
        slot = selected_slot(old_tree, tree)
        assert slot != previous_slot
        previous_slot = slot
        read(root / f"confirmed-{tag}", archive, tag, 10 + tag)
        record("acknowledged_save", tag=tag, live_rotations_per_shard=tag + 1, vector=cut, slot=slot)

    # While both tables rotate twice, the selected archive must continue to restore the old state.
    writer.do("rotate 13")
    writer.do("rotate 14")
    writer.do("set 3")
    read(root / "after-live-reuse", archive, 2, 12)
    assert tree == archive_bytes(archive)
    writer.end()
    record("confirmed_image_survives_two_live_slot_rotations", tag=2)

    for stage, expected, pad in [("before", 2, 12), ("after", 3, 14)]:
        copy = root / f"crash-{stage}"
        shutil.copytree(archive, copy)
        writer = Writer(live, copy, stage)
        writer.send("save")
        assert writer.line() == stage.upper()
        contended = root / f"contended-{stage}"
        error = reject(contended, copy)
        assert "WouldBlock" in error and not contended.exists(), error
        record("archive_in_use", stage=stage, recovery_result=error)
        writer.kill()
        read(root / f"reopen-{stage}", copy, expected, pad)
        record("process_kill", boundary=stage + "_selector_rename", signal="SIGKILL",
               recovered_tag=expected, recovered_pad=pad)
        # Use the same deficiently completed archive again and check that the next ack is valid.
        writer = Writer(live, copy)
        writer.do("set 4")
        writer.save()
        writer.end()
        read(root / f"retried-{stage}", copy, 4, 14)
        record("retry_after_" + stage + "_kill", recovered_tag=4)
        # Reset the live data between independent SIGKILL trials.
        writer = Writer(live, archive)
        writer.do("set 3")
        writer.end()

    source = archive / slot
    files = sorted(p for p in source.rglob("*") if p.is_file() and p.name != ".lock")
    assert any(p.name.startswith("wal.") for p in files)
    assert any(p.name.startswith("snapshot.") for p in files)

    for number, path in enumerate([archive / "epoch.root", *files]):
        relative = path.relative_to(archive)
        for kind in ("missing", "short", "changed"):
            broken = root / f"damaged-{number}-{kind}"
            shutil.copytree(archive, broken)
            target = broken / relative
            initial = target.read_bytes()
            assert initial, relative
            if kind == "missing":
                target.unlink()
            elif kind == "short":
                target.write_bytes(initial[:-1])
            else:
                target.write_bytes(initial[:-1] + bytes([initial[-1] ^ 1]))
            damaged_tree = archive_bytes(broken)
            error = reject(root / f"reject-{number}-{kind}", broken)
            assert archive_bytes(broken) == damaged_tree, f"damaged archive mutated: {relative}"
            record("confirmed_file_damage_rejected", file=str(relative), damage=kind, error=error)

    for number, wal in enumerate(sorted(source.glob("shard-*/wal.*"))):
        relative = wal.relative_to(archive)
        broken = root / f"whole-record-suffix-lost-{number}"
        shutil.copytree(archive, broken)
        data = wal.read_bytes()
        assert data[:8] == b"NZSWAL01"
        pos = 36
        while pos < len(data):
            previous = pos
            key_len = int.from_bytes(data[pos + 9:pos + 13], "little")
            val_len = int.from_bytes(data[pos + 13:pos + 17], "little")
            pos += 17 + key_len + val_len + 4
        assert pos == len(data) and previous > 36
        (broken / relative).write_bytes(data[:previous])
        error = reject(root / f"reject-valid-boundary-{number}", broken)
        record("whole_valid_final_WAL_record_lost", file=str(relative), error=error)

    # Mutate a full previous-generation counterpart at its current-generation location.
    other = archive / ("image.1" if slot == "image.0" else "image.0")
    for number, path in enumerate(files):
        shard = path.parent.name
        prefix = path.name.split(".")[0]
        matches = list((other / shard).glob(prefix + ".*")) if "." in path.name else [other / shard / prefix]
        matches = [p for p in matches if p.is_file() and p.read_bytes() != path.read_bytes()]
        if not matches:
            continue
        broken = root / f"stale-{number}"
        shutil.copytree(archive, broken)
        relative = path.relative_to(archive)
        shutil.copyfile(matches[0], broken / relative)
        error = reject(root / f"reject-stale-{number}", broken)
        record("stale_generation_file_rejected", file=str(relative), error=error)
