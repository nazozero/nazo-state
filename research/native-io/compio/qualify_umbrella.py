"""Build through the compio facade and exercise blocked-operation retirement on native hosts."""
import contextlib
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time

from compare import BASE, COMPIO, HERE, digest, env, git, run


def build_umbrella(tmp, upstream):
    tree = tmp / "source"
    subprocess.run(["git", "clone", "-q", "--shared", "--no-checkout", run.ROOT, tree], check=True)
    git(tree, "checkout", "-q", "--detach", BASE)
    subprocess.run([sys.executable, HERE / "full/apply.py", tree, upstream], check=True)
    crate = tree / "crates/nazo-state-server"
    manifest = crate / "Cargo.toml"
    lines = [line for line in manifest.read_text().splitlines() if not line.startswith("compio-")]
    pos = lines.index("[dependencies]") + 1
    lines.insert(pos, f'compio = {{ path = {json.dumps((upstream/"compio").as_posix())}, default-features = false, features = ["net", "time", "polling", "io-uring"] }}')
    manifest.write_text("\n".join(lines) + "\n")
    for name in ("compio_full.rs", "compio_owners.rs"):
        path = crate / "src" / name
        code = path.read_text()
        for module in ("buf", "driver", "io", "net", "runtime"):
            code = code.replace(f"compio_{module}::", f"compio::{module}::")
        code = code.replace("use compio::runtime::{Runtime, spawn, time};",
                            "use compio::runtime::{Runtime, spawn};\nuse compio::time;")
        # Qualification-only observation, outside all timing runs.
        code = code.replace("time::sleep(MAINTENANCE).await;\n                if let Err(e) = maintenance.sweep()", 
                            'time::sleep(MAINTENANCE).await;\n                marker(&SWEEP, "sweep");\n                if let Err(e) = maintenance.sweep()')
        code = code.replace("time::sleep(MAINTENANCE).await;\n                    if let Err(e) = db.sweep()",
                            'time::sleep(MAINTENANCE).await;\n                    marker(&SWEEP, "sweep");\n                    if let Err(e) = db.sweep()')
        code = code.replace("if let Err(e) = maint.sweep()", 'marker(&SWEEP, "sweep"); if let Err(e) = maint.sweep()')
        if name == "compio_owners.rs":
            marker = "                    let local = Rc::new(Cell::new(0));"
            assert code.count(marker) == 1, "worker startup point changed"
            code = code.replace(marker, '''
                    if index == 0 && std::env::var_os("NAZO_QUALIFY_OWNER_EXIT").is_some() {
                        time::sleep(Duration::from_millis(500)).await;
                        return;
                    }
''' + marker)
        code = code.replace("if let Poll::Ready(done) = first { return Ok(done); }",
                            'if let Poll::Ready(done) = first { marker(&READY, "ready-write"); return Ok(done); }\n        marker(&PENDING, "pending-write");')
        code = code.replace("let _ = peer.socket.close().await;",
                            'if let Err(err) = peer.socket.close().await { eprintln!("completion-close error: {err}"); }')
        if name == "compio_full.rs":
            code += """
use std::sync::atomic::{AtomicBool, Ordering};
static SWEEP: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicBool = AtomicBool::new(false);
fn marker(once: &AtomicBool, label: &str) {
    if !once.swap(true, Ordering::Relaxed) { eprintln!("qual-observed {label}"); }
}
"""
        path.write_text(code)
    target = tmp / "target"
    subprocess.run(["cargo", "build", "--release", "-p", "nazo-state-server", "--target-dir", target], cwd=tree, check=True)
    features = subprocess.check_output(["cargo", "tree", "-p", "nazo-state-server", "-e", "normal,features"],
                                       cwd=tree, text=True)
    if "compio v0.20.0-beta.2" not in features or any(x in features for x in ("compio-quic v", "compio-tls v")):
        raise RuntimeError("unexpected compio facade feature graph")
    return target / "release" / ("nazo-state-server" + run.EXE)


def ready_sock(port):
    sock = run.connect(port)
    try:
        sock.settimeout(0.6)
        sock.sendall(run.frame(b"PING"))
        run.expect(sock, b"+PONG\r\n")
        return sock
    except BaseException:
        sock.close()
        raise


def retire(binary, tmp, owners):
    partial = run.frame(b"PING")[:-2]
    held = b'v' * (1024 * 1024)
    log = tmp / f"qualification-{owners}.log"
    with log.open("w") as err, subprocess.Popen(
        [binary, "127.0.0.1:0", "2"], stdout=subprocess.PIPE, stderr=err, text=True
    ) as proc:
        try:
            raw = proc.stdout.readline().strip()
            if not raw.startswith("127.0.0.1:"):
                raise RuntimeError("service did not publish its bound address")
            port = int(raw.rsplit(":", 1)[1])
            with contextlib.ExitStack() as peers:
                idle = peers.enter_context(ready_sock(port))
                slow = peers.enter_context(ready_sock(port))
                slow.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
                slow.sendall(run.frame(b"SET", b"large", held))
                run.expect(slow, b"+OK\r\n")
                start = time.monotonic()
                idle.sendall(partial)
                slow.sendall(run.frame(b"GET", b"large") * 64)
                # The slow reader stays open and consumes none of the large replies.
                time.sleep(.15)
                try:
                    third = ready_sock(port)
                except (AssertionError, OSError):
                    pass
                else:
                    third.close()
                    raise RuntimeError("the two stalled peers did not occupy both permits")
                time.sleep(9.5)
                for _ in range(2):
                    while time.monotonic() - start < 18:
                        try:
                            fresh = ready_sock(port)
                        except (AssertionError, OSError):
                            time.sleep(.08)
                        else:
                            peers.enter_context(fresh)
                            break
                    else:
                        raise RuntimeError("both stalled permits were not reclaimed independently")
                idle.settimeout(1)
                try:
                    assert idle.recv(1) == b"", "partial frame produced output"
                except ConnectionResetError:
                    pass
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait(timeout=12)
    diagnostic = log.read_text(errors="replace")
    for row in diagnostic.splitlines():
        print(f"owners={owners} {row}", flush=True)
    if "qual-observed sweep" not in diagnostic or "qual-observed pending-write" not in diagnostic:
        raise RuntimeError("maintenance or a pending completion was not observed")
    if "completion-close error:" in diagnostic or "maintenance:" in diagnostic or "panicked at" in diagnostic:
        raise RuntimeError("runtime failed while retiring blocked clients")
    run.record(umbrella=True, owners=owners, partial_and_blocked_retired=True, both_permits_reused=True,
               pending_send=True, immediate_send="qual-observed ready-write" in diagnostic)


def owner_exit(binary, tmp):
    log = tmp / "exit.log"
    with env(NAZO_COMPIO_OWNERS="2", NAZO_QUALIFY_OWNER_EXIT="1"):
        with log.open("w") as stderr, subprocess.Popen(
                [binary, "127.0.0.1:0", "2"], stdout=subprocess.PIPE, stderr=stderr, text=True) as proc:
            try:
                assert proc.stdout.readline().startswith("127.0.0.1:")
                # No client connects. The failed owner alone must wake a pending Accept.
                if proc.wait(timeout=8) == 0:
                    raise RuntimeError("service reported clean shutdown after losing an owner")
            finally:
                if proc.poll() is None:
                    proc.kill()
                proc.wait()
    if "Compio owner exited" not in log.read_text(errors="replace"):
        raise RuntimeError("unexpected failure while retiring the acceptor")
    run.record(umbrella=True, worker_exit_woke_idle_accept=True)


if __name__ == "__main__":
    upstream = Path(sys.argv[1]).resolve()
    assert git(upstream, "rev-parse", "HEAD") == COMPIO
    with tempfile.TemporaryDirectory() as stage:
        tmp = Path(stage)
        binary = build_umbrella(tmp, upstream)
        run.record(umbrella_sha256=digest(binary), compio=COMPIO, host=sys.platform)
        owner_exit(binary, tmp)
        for owners in ("1", "2"):
            with env(NAZO_COMPIO_OWNERS=owners, NAZO_COMPIO_TIMER="lazy"):
                run.controls(binary, "facade-" + owners, tmp)
                run.wal_control(binary, "facade-" + owners, tmp, "sync")
                retire(binary, tmp, owners)
