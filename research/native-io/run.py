"""Build and measure two Git revisions and one native RESP peer on the same host."""
import argparse
import contextlib
import ctypes
import csv
import hashlib
import json
import os
import platform
from pathlib import Path
import random
import shutil
import socket
import subprocess as sp
import sys
import tempfile
import threading
import time
import urllib.request
import zipfile

import psutil


ROOT = Path(__file__).resolve().parents[2]
OUT = Path(os.environ.get("NATIVE_IO_RESULTS", ROOT / "native-results"))
FAILURES = []
WINDOWS = os.name == "nt"
LINUX = sys.platform.startswith("linux")
EXE = ".exe" if WINDOWS else ""
OUT.mkdir(exist_ok=True)


def record(**data):
    with (OUT / "results.jsonl").open("a", encoding="utf8") as output:
        print(json.dumps(data, sort_keys=True), file=output)
    print(data, flush=True)


def attempt(version, phase, action):
    try:
        return action()
    except Exception as error:
        entry = dict(version=version, phase=phase, status="failed", error=str(error))
        FAILURES.append(entry)
        record(**entry)
        return None


def build(tree, target, package, name, allow_failure=False, features=()):
    command = ["cargo", "build", "--release", "--locked", "--target-dir", str(target)]
    command += (["-p", "nazo-state", "--features", "persistence", "--example", "io_probe"]
                if package == "embedded" else ["-p", "nazo-state-server"])
    if features:
        command += ["--features", ",".join(features)]
    with (OUT / f"{name}-{package}.log").open("w", encoding="utf8") as output:
        result = sp.run(command, cwd=tree, stdout=output, stderr=sp.STDOUT)
    if result.returncode:
        if allow_failure:
            record(version=name, build=package, result="unsupported baseline", code=result.returncode)
            return None
        raise RuntimeError((OUT / f"{name}-{package}.log").read_text(encoding="utf8")[-4500:])
    path = (target / "release/examples/io_probe" if package == "embedded"
            else target / "release/nazo-state-server")
    path = path.with_suffix(EXE)
    record(version=name, build=package, sha256=hashlib.sha256(path.read_bytes()).hexdigest())
    return path


def peer_binary(tmp):
    if override := os.environ.get("NATIVE_IO_PEER"):
        return Path(override)
    if WINDOWS:
        url = ("https://github.com/microsoft/garnet/releases/download/v2.2.15/"
               "win-x64-based-readytorun.zip")
        data = urllib.request.urlopen(url, timeout=120).read()
        assert hashlib.sha256(data).hexdigest() == "4edb21afc42d036b2e7feca27e982377988097428e32d0cdf300c07ca822d42a"
        archive = tmp / "garnet.zip"
        archive.write_bytes(data)
        with zipfile.ZipFile(archive) as file:
            file.extractall(tmp / "garnet")
        return next(p for p in (tmp / "garnet").rglob("*.exe") if p.name.lower() == "garnetserver.exe")
    archive = tmp / "valkey.tar.gz"
    urllib.request.urlretrieve("https://github.com/valkey-io/valkey/archive/refs/tags/9.2.1.tar.gz", archive)
    assert hashlib.sha256(archive.read_bytes()).hexdigest() == "fec5d34ac6f5c7f35cddcaae368734d8a789f1af2f7c29853e790f093d848d71"
    sp.run(["tar", "-xzf", str(archive)], cwd=tmp, check=True)
    source = tmp / "valkey-9.2.1"
    with (OUT / "valkey-build.log").open("w") as output:
        sp.run(["make", "-j3", "BUILD_TLS=no", "valkey-server"], cwd=source,
               stdout=output, stderr=sp.STDOUT, check=True)
    return source / "src/valkey-server"


def frame(*parts):
    return b"*%d\r\n" % len(parts) + b"".join(b"$%d\r\n" % len(p) + p + b"\r\n" for p in parts)


def expect(sock, expected):
    buf = bytearray()
    while len(buf) < len(expected):
        data = sock.recv(len(expected) - len(buf))
        if not data:
            break
        buf.extend(data)
    assert buf == expected, (len(buf), buf[:80], len(expected))


def connect(port):
    sock = socket.create_connection(("127.0.0.1", port), timeout=8)
    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    return sock


@contextlib.contextmanager
def launch(binary, label, mode=None, path=None, limit=16, deny_ring=False):
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    env = os.environ.copy()
    env.pop("NAZO_NETWORK_IO", None)
    if label in ("uring", "uring-payload", "epoll", "iocp-payload", "afd-owner", "iocp-mux-batch"):
        env["NAZO_NETWORK_IO"] = label
    if label == "valkey":
        args = ["--bind", "127.0.0.1", "--port", str(port), "--save", "", "--appendonly", "no"]
    elif label == "garnet":
        args = ["--bind", "127.0.0.1", "--port", str(port)]
    else:
        args = [f"127.0.0.1:{port}", str(limit)]
        if mode:
            args += [str(path), mode]
    logfile = f"{label}-denied-uring.log" if deny_ring else f"{label}-service.log"
    command = [str(binary), *args]
    if deny_ring:
        command = [sys.executable, __file__, "--deny-ring-run", *command]
    with (OUT / logfile).open("ab") as output:
        log_start = output.tell()
        proc = sp.Popen(command, env=env, stdout=output, stderr=sp.STDOUT)
        try:
            # A fresh Windows runner may spend over 30s loading the peer's .NET image.
            deadline = time.monotonic() + (90 if label == "garnet" else 30)
            while time.monotonic() < deadline:
                if proc.poll() is not None:
                    raise RuntimeError(f"{label} exited with {proc.returncode}; see service log")
                if limit == 1:
                    # A readiness connection would occupy the only admission slot.
                    with (OUT / logfile).open("rb") as log:
                        log.seek(log_start)
                        if f"127.0.0.1:{port}".encode() in log.read().splitlines():
                            break
                    time.sleep(.03)
                    continue
                try:
                    sock = connect(port)
                except OSError:
                    time.sleep(.03)
                    continue
                with sock:
                    sock.sendall(frame(b"PING"))
                    expect(sock, b"+PONG\r\n")
                break
            else:
                raise TimeoutError(f"{label} startup")
            yield port, psutil.Process(proc.pid)
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait(timeout=10)


def controls(binary, label, tmp):
    value = b"j" * 131072
    with launch(binary, label) as (port, _):
        with connect(port) as sock:
            packet = frame(b"SET", b"fragment", value)
            for pos in range(0, len(packet), 997):
                sock.sendall(packet[pos:pos + 997])
            expect(sock, b"+OK\r\n")
            sock.sendall(frame(b"GET", b"fragment") + frame(b"PING"))
            sock.shutdown(socket.SHUT_WR)
            expect(sock, b"$131072\r\n" + value + b"\r\n+PONG\r\n")
        # Leave a connection backpressured; a different client must still progress.
        with connect(port) as slow, connect(port) as fast:
            slow.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 8192)
            slow.sendall(frame(b"GET", b"fragment") * 96)
            fast.sendall(frame(b"PING"))
            expect(fast, b"+PONG\r\n")
        for _ in range(64):
            with connect(port) as sock:
                sock.sendall(frame(b"PING"))
                expect(sock, b"+PONG\r\n")
    record(version=label, fragmented_half_close_backpressure_churn="passed")


def wal_control(binary, label, tmp, mode):
    value = b"j" * 131072
    path = tmp / f"tcp-wal-{label}-{mode}"
    with launch(binary, label, mode, path) as (port, _), connect(port) as sock:
        sock.sendall(frame(b"SET", b"after", value))
        expect(sock, b"+OK\r\n")
    # launch() killed the whole process after the ACK.
    with launch(binary, label, mode, path) as (port, _), connect(port) as sock:
        sock.sendall(frame(b"GET", b"after"))
        expect(sock, b"$131072\r\n" + value + b"\r\n")
    record(version=label, tcp_reopen_after_process_kill=mode)


def windows_acl(binary, tmp):
    parent = tmp / "acl-parent"
    state = parent / "writable-child"
    state.mkdir(parents=True)
    with launch(binary, "candidate", "sync", state) as (port, _), connect(port) as sock:
        sock.sendall(frame(b"SET", b"acl", b"ok"))
        expect(sock, b"+OK\r\n")
    account = sp.check_output(["whoami", "/user", "/fo", "csv", "/nh"], text=True)
    sid = "*" + next(csv.reader([account.strip()]))[1]
    # No CI/OI flags: the deny ACE applies to this new test directory alone.
    sp.run(["icacls", str(parent), "/deny", sid + ":(W)"], check=True)
    try:
        # The child remains writable; only the ancestor handle should fail.
        file = state / "can-write"
        file.write_bytes(b"ok")
        file.unlink()
        result = sp.run([str(binary), "127.0.0.1:0", "1", str(state), "sync"],
                        capture_output=True, timeout=12, text=True)
        if result.returncode == 0 or result.stdout.strip() or "code: 5" not in result.stderr:
            raise RuntimeError(f"unexpected denied open: {result.returncode}, {result.stdout}, {result.stderr}")
    finally:
        sp.run(["icacls", str(parent), "/remove:d", sid], check=True)
    with launch(binary, "candidate", "sync", state) as (port, _), connect(port) as sock:
        sock.sendall(frame(b"GET", b"acl"))
        expect(sock, b"$2\r\nok\r\n")
    record(windows_parent_only_acl="child writable; denied open before listen; value verified on retry")


def cpu_seconds(proc):
    c = proc.cpu_times()
    return c.user + c.system


def cpu_result(seconds, count):
    # Windows accounting and Linux /proc CPU counters can quantize short
    # intervals to one scheduler tick (or zero). Retain that raw observation.
    resolution = 0.016 if WINDOWS else 1 / os.sysconf("SC_CLK_TCK") if LINUX else 1e-6
    return dict(cpu_seconds=seconds, cpu_ns_per_op=(
        round(seconds * 1e9 / count, 2) if seconds >= 2 * resolution else None))


def bench(binary, label, probe, iteration, limit=16):
    with launch(binary, label, limit=limit) as (port, proc):
        panels = [("tcp", 1, 1, 16000, 24), ("tcp", 8, 16, 5000, 24),
                  ("tcp", 4, 1, 600, 65536), ("tcp-mixed", 8, 16, 5000, 24)]
        if limit == 1:
            _, clients, depth, rounds, size = panels[0]
            args = [str(probe), "tcp-single", f"127.0.0.1:{port}", str(rounds), str(size)]
            row = metered_probe(args, proc)
            record(version=label, round=iteration, connection_limit=limit, mode="tcp-get",
                   clients=clients, depth=depth, bytes=size, **row)
            return
        for op, clients, depth, rounds, size in panels:
            with connect(port) as sock:
                sock.sendall(frame(b"SET", b"k", b"v" * size))
                expect(sock, b"+OK\r\n")
            args = [str(probe), op, f"127.0.0.1:{port}", str(clients), str(depth)]
            sp.check_output(args + ["80", str(size)], timeout=45)
            before = cpu_seconds(proc)
            result = json.loads(sp.check_output(args + [str(rounds), str(size)], timeout=90))
            cpu = cpu_seconds(proc) - before
            record(version=label, round=iteration, connection_limit=limit,
                   mode="tcp-get" if op == "tcp" else "tcp-mixed80", clients=clients, depth=depth,
                   bytes=size, rss_after_bytes=proc.memory_info().rss,
                   **cpu_result(cpu, result["count"]), **result)


def connection_churn(binary, label, iteration):
    ping = frame(b"PING")
    count = 512
    with launch(binary, label) as (port, proc):
        latency = []
        before = cpu_seconds(proc)
        start = time.perf_counter_ns()
        for _ in range(count):
            t = time.perf_counter_ns()
            with connect(port) as sock:
                sock.sendall(ping)
                expect(sock, b"+PONG\r\n")
            latency.append(time.perf_counter_ns() - t)
        elapsed = time.perf_counter_ns() - start
        record(version=label, round=iteration, mode="connect-ping-close", count=count, wall_ns=elapsed,
               p99_ns=sorted(latency)[(99 * count + 99) // 100 - 1],
               rss_after_bytes=proc.memory_info().rss, **cpu_result(cpu_seconds(proc) - before, count))


def idle_connections(binary, label):
    with launch(binary, label, limit=96) as (port, proc), contextlib.ExitStack() as peers:
        for i in range(1, 65):
            sock = peers.enter_context(connect(port))
            sock.sendall(frame(b"PING"))
            expect(sock, b"+PONG\r\n")
            if i in (1, 64):
                record(version=label, idle_connections=i, threads=proc.num_threads(),
                       rss_bytes=proc.memory_info().rss)


def durable_panel(binary, label, path, mode, iteration):
    # A finite set of per-key values changes every pass. Check each complete ACK.
    packets = [frame(b"SET", i.to_bytes(4, "little"), bytes([v]) * 1024)
               for v in (0, 1) for i in range(32)]
    count = 512
    with launch(binary, label, mode, path) as (port, proc), connect(port) as sock:
        latency = []
        before = cpu_seconds(proc)
        start = time.perf_counter_ns()
        for n in range(count):
            t = time.perf_counter_ns()
            sock.sendall(packets[n % len(packets)])
            expect(sock, b"+OK\r\n")
            latency.append(time.perf_counter_ns() - t)
        elapsed = time.perf_counter_ns() - start
        record(version=label, mode="tcp-" + mode, round=iteration, count=count, wall_ns=elapsed,
               p99_ns=sorted(latency)[(99 * count + 99) // 100 - 1], samples=count,
               rss_after_bytes=proc.memory_info().rss, **cpu_result(cpu_seconds(proc) - before, count))


def embedded(probe, mode, path):
    # The child pauses before the measured loop and before releasing the store.
    # Reopen and checkpoint validation then runs outside its measured window.
    return metered_probe([str(probe), mode, str(path)])


def metered_probe(args, server=None):
    with sp.Popen(args, stdin=sp.PIPE, stdout=sp.PIPE,
                  stderr=sp.PIPE, text=True) as child:
        timer = threading.Timer(90, child.kill)
        timer.start()
        try:
            if child.stdout.readline().strip() != "ready":
                raise RuntimeError(child.stderr.read()[-800:] or "probe exited before measurement")
            proc = server or psutil.Process(child.pid)
            start = cpu_seconds(proc)
            child.stdin.write("\n")
            child.stdin.flush()
            result = child.stdout.readline()
            if not result:
                raise RuntimeError(child.stderr.read()[-800:] or "probe exited during measurement")
            row = json.loads(result)
            row.update(cpu_result(cpu_seconds(proc) - start, row["count"]))
            row["rss_after_bytes" if server else "rss_at_loop_end_bytes"] = proc.memory_info().rss
            _, err = child.communicate("\n")
            if child.returncode:
                raise RuntimeError(err[-800:] or f"probe exited {child.returncode}")
            return row
        finally:
            timer.cancel()
            if child.poll() is None:
                child.kill()


def deny_ring_and_exec(command):
    # Install one filter in this disposable process before exec. The CI worker
    # and all ordinary benchmark processes retain their original syscall policy.
    sec = ctypes.CDLL("libseccomp.so.2", use_errno=True)
    sec.seccomp_init.argtypes = [ctypes.c_uint32]
    sec.seccomp_init.restype = ctypes.c_void_p
    sec.seccomp_syscall_resolve_name.argtypes = [ctypes.c_char_p]
    sec.seccomp_rule_add.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_int, ctypes.c_uint]
    sec.seccomp_load.argtypes = [ctypes.c_void_p]
    sec.seccomp_release.argtypes = [ctypes.c_void_p]
    rule = sec.seccomp_syscall_resolve_name(b"io_uring_setup")
    filter_ctx = sec.seccomp_init(0x7fff0000)  # SCMP_ACT_ALLOW
    if rule < 0 or not filter_ctx:
        raise RuntimeError("cannot allocate io_uring_setup filter")
    try:
        # SCMP_ACT_ERRNO(EPERM)
        if sec.seccomp_rule_add(filter_ctx, 0x00050001, rule, 0) or sec.seccomp_load(filter_ctx):
            raise RuntimeError("cannot install io_uring_setup filter")
    finally:
        sec.seccomp_release(filter_ctx)
    if ring_setup_errno() != 1:
        raise RuntimeError("filter did not deny io_uring_setup")
    os.execv(command[0], command)


def ring_setup_errno():
    # io_uring_setup is 425 on the CI's Linux x86-64. Measure the actual policy.
    if platform.machine() not in ("x86_64", "aarch64"):
        return None
    libc = ctypes.CDLL(None, use_errno=True)
    fd = libc.syscall(425, 8, ctypes.create_string_buffer(120))
    if fd < 0:
        return ctypes.get_errno()
    os.close(fd)
    return 0


def study(tmp, base, rounds):
    source = Path(__file__).with_name("probe.rs")
    servers = {}
    probes = {}
    for name, revision in (("main", base), ("candidate", "HEAD")):
        tree = tmp / name
        # Use an isolated checkout for the fixture; never write to the original tree.
        sp.run(["git", "clone", "-q", "--no-hardlinks", "--no-checkout", str(ROOT), str(tree)], check=True)
        sp.run(["git", "checkout", "-q", "--detach", revision], cwd=tree, check=True)
        record(version=name, commit=sp.check_output(["git", "rev-parse", "HEAD"], cwd=tree, text=True).strip())
        shutil.copyfile(source, tree / "examples/io_probe.rs")
        allow_failure = name == "main" and not LINUX
        probes[name] = attempt(name, "build-embedded", lambda: build(
            tree, tmp / f"build-{name}", "embedded", name, allow_failure))
        server = attempt(name, "build-server", lambda: build(
            tree, tmp / f"build-{name}", "server", name, allow_failure))
        if server:
            servers[name] = server

    if not LINUX and "candidate" in servers:
        def retirement_test():
            result = sp.check_output(
                ["cargo", "test", "--release", "--locked", "--target-dir", str(tmp / "build-candidate"),
                 "-p", "nazo-state-server", "--bin", "nazo-state-server", "level_read_and_retired_registration"],
                cwd=tmp / "candidate", timeout=300, text=True)
            if "1 passed" not in result:
                raise RuntimeError(f"native registration test did not execute: {result[-500:]}")
            record(native_level_read_retirement="passed")
        attempt("candidate", "native registration retirement", retirement_test)

    if LINUX and "candidate" in servers:
        # The shipping candidate is already the epoll arm. Keep the research
        # executable in another target directory to preserve its measured bytes.
        research = build(tmp / "candidate", tmp / "build-uring", "server", "uring",
                         features=("research-uring",))
        def restricted():
            with launch(servers["candidate"], "candidate", deny_ring=True):
                pass  # launch verified the full PONG reply
            try:
                with launch(research, "uring", deny_ring=True):
                    pass
            except RuntimeError:
                err = (OUT / "uring-denied-uring.log").read_text(errors="replace").lower()
                if "operation not permitted" not in err:
                    raise RuntimeError(f"strict backend failed without confirming EPERM: {err[-300:]}")
                record(denied_io_uring_setup="EPERM confirmed; default PONG; explicit ring rejected")
                return
            raise AssertionError("forced ring unexpectedly succeeded under seccomp")
        attempt("candidate", "restricted io_uring_setup", restricted)
        errno = ring_setup_errno()
        record(io_uring_setup_errno=errno)
        if errno in (1, 13, 38):  # EPERM, EACCES, ENOSYS
            record(version="uring", status="unavailable: kernel policy or missing syscall")
            def strict_unavailable():
                try:
                    with launch(research, "uring"):
                        pass
                except RuntimeError:
                    record(uring_strict_unavailable="startup rejected")
                    return
                raise AssertionError("strict uring silently fell back")
            attempt("uring", "strict backend selection", strict_unavailable)
        else:
            servers["uring"] = research
            def ring_tests():
                result = sp.check_output(
                    ["cargo", "test", "--release", "--locked", "--target-dir", str(tmp / "build-uring"),
                     "-p", "nazo-state-server", "--features", "research-uring",
                     "readiness_rearm_cancel_and_slot_reuse", "--", "--ignored"],
                    cwd=tmp / "candidate", timeout=150, text=True)
                if "1 passed" not in result:
                    raise RuntimeError(f"native ring test did not execute: {result[-500:]}")
                record(uring_rearm_cancel_slot_reuse="passed")
            attempt("uring", "native rearm/cancel", ring_tests)

        def paired_io():
            tree = tmp / "candidate"
            target = tmp / "build-uring"
            sp.run(["cargo", "build", "--release", "--locked", "-p", "nazo-state-server",
                    "--features", "research-uring", "--example", "linux_socket_batch", "--example", "linux_wal_io",
                    "--target-dir", str(target)], cwd=tree, check=True)
            examples = target / "release/examples"
            for r in range(4):
                modes = ["direct", "uring"] if "uring" in servers else ["direct"]
                if r % 2:
                    modes.reverse()
                for mode in modes:
                    for sockets, size in ((1, 64), (16, 64), (16, 4096)):
                        output = sp.check_output([str(examples / "linux_socket_batch"), mode,
                                                  str(sockets), str(size), "2000"],
                                                 cwd=tree, text=True, timeout=90)
                        record(round=r, socket_batch=mode, sockets=sockets, size=size, output=output.strip())
                    for policy in ("write", "sync"):
                        directory = tmp / f"wal-io-{mode}-{policy}-{r}"
                        output = sp.check_output([str(examples / "linux_wal_io"), mode, policy,
                                                  str(directory), "1024", "256"],
                                                 cwd=tree, text=True, timeout=90)
                        record(round=r, wal_io=mode, policy=policy, output=output.strip())
        attempt("candidate", "native socket and file I/O", paired_io)

    if sys.platform == "darwin" and "candidate" in servers:
        def portable_kqueue():
            tree = tmp / "candidate"
            package = tree / "crates/nazo-state-server"
            portable = package / "src/native_io/portable.rs"
            source = portable.read_text()
            direct = '#[cfg(target_os = "macos")]\n#[path = "darwin.rs"]\nmod notifications;'
            assert source.count(direct) == 1, "direct Darwin module declaration changed"
            source = source.replace(direct, "")
            # Locate just the cfg governing the generic notifications module.
            lines = source.splitlines()
            module = lines.index("mod notifications {")
            selector = lines[module - 1]
            assert 'target_os = "macos"' in selector, "portable notifications selector changed"
            cfg = 'target_os = "macos"'
            lines[module - 1] = selector.replace(cfg + ", ", "").replace(", " + cfg, "")
            portable.write_text("\n".join(lines) + "\n")
            manifest = package / "Cargo.toml"
            tomo = manifest.read_text()
            scope = 'cfg(not(any(target_os = "linux", target_os = "macos", target_os = "illumos", target_os = "solaris")))'
            assert tomo.count(scope) == 1, "low-level polling dependency scope changed"
            manifest.write_text(tomo.replace(scope, scope.replace(', target_os = "macos"', "")))
            return build(tree, tmp / "build-portable-kqueue", "server", "kqueue-portable")
        server = attempt("kqueue-portable", "build generic kqueue server", portable_kqueue)
        if server:
            servers["kqueue-portable"] = server

    if "uring" in servers:
        def payload_server():
            tree = tmp / "candidate"
            patch = tree / "research/native-io/linux-resp-payload.patch"
            sp.run(["git", "apply", str(patch)], cwd=tree, check=True)
            target = tmp / "build-payload"
            server = build(tree, target, "server", "uring-payload", features=("research-uring",))
            def mixed_completion_test():
                out = sp.check_output(
                    ["cargo", "test", "--release", "--locked", "--target-dir", str(target),
                     "-p", "nazo-state-server", "--features", "research-uring", "--bin", "nazo-state-server",
                     "mixed_completion_payload_short_read_eof_and_would_block", "--", "--ignored"],
                    cwd=tree, timeout=240, text=True)
                if "1 passed" not in out:
                    raise RuntimeError(f"real mixed completion test missing: {out[-500:]}")
                record(uring_mixed_short_read_eof_and_would_block="passed")
            attempt("uring-payload", "mixed payload completion lifetime", mixed_completion_test)
            return server
        server = attempt("uring-payload", "build patched RESP server", payload_server)
        if server:
            servers["uring-payload"] = server

    if WINDOWS and "candidate" in servers:
        attempt("candidate", "ancestor directory flush failure and retry",
                lambda: windows_acl(servers["candidate"], tmp))
        def windows_payload():
            tree = tmp / "candidate"
            target = tmp / "build-candidate"
            sp.run(["cargo", "build", "--release", "--locked", "-p", "nazo-state-server",
                    "--example", "windows_payload", "--target-dir", str(target)], cwd=tree, check=True)
            exe = target / "release/examples/windows_payload.exe"
            sp.run([str(exe), "cancel"], cwd=tree, check=True, timeout=90)
            record(windows_overlapped_cancellation="passed")
            for size in (32, 16384):
                for r in range(4):
                    for mode in (("overlapped", "afd") if r % 2 else ("afd", "overlapped")):
                        output = sp.check_output([str(exe), mode, str(size), "4096"],
                                                 cwd=tree, text=True, timeout=90)
                        record(round=r, socket_payload=mode, size=size, output=output.strip())
        attempt("candidate", "Windows payload completion", windows_payload)

        def overlapped_server():
            tree = tmp / "candidate"
            patch = tree / "research/native-io/windows-resp-payload.patch"
            sp.run(["git", "apply", str(patch)], cwd=tree, check=True)
            test = "windows_resp::tests::single_slot_owner_releases_permit_after_socket_eof"
            output = sp.check_output(["cargo", "test", "--locked", "-p", "nazo-state-server",
                                      "--bin", "nazo-state-server", "--target-dir", str(tmp / "build-iocp"),
                                      test, "--", "--exact"], cwd=tree, text=True, timeout=300)
            if "1 passed" not in output:
                raise RuntimeError(f"{test} missing: {output[-500:]}")
            record(version="iocp-payload", passed_test=test)
            return build(tree, tmp / "build-iocp", "server", "iocp-payload")
        server = attempt("iocp-payload", "build preposted receive RESP server", overlapped_server)
        if server:
            servers["iocp-payload"] = server
            servers["afd-owner"] = server

        def multiplexed_server():
            tree = tmp / "win-mux"
            sp.run(["git", "worktree", "add", "-q", "--detach", str(tree), "HEAD"],
                   cwd=tmp / "candidate", check=True)
            patch = tree / "research/native-io/windows-mux-payload.patch"
            sp.run(["git", "apply", str(patch)], cwd=tree, check=True)
            command = ["cargo", "test", "--locked", "-p", "nazo-state-server", "--bin", "nazo-state-server",
                       "--target-dir", str(tmp / "build-iocp-mux")]
            shutdown = "multiplexed_shutdown_drains_pending_receive_and_releases_permit"
            cached = "batch_mixed_statuses_and_cached_shutdown"
            for backend, test in (("iocp-mux", shutdown), ("iocp-mux-batch", shutdown),
                                  ("iocp-mux-batch", cached)):
                output = sp.check_output(command + [test], cwd=tree, text=True, timeout=300,
                                         env={**os.environ, "NAZO_NETWORK_IO": backend})
                if "1 passed" not in output:
                    raise RuntimeError(f"{backend} {test} missing: {output[-500:]}")
                record(version=backend, passed_test=test)
            return build(tree, tmp / "build-iocp-mux", "server", "iocp-mux")
        server = attempt("iocp-mux", "build fixed-owner shared completion port", multiplexed_server)
        if server:
            servers["iocp-mux"] = server
            servers["iocp-mux-batch"] = server

    for name, binary in servers.items():
        attempt(name, "network contracts", lambda: controls(binary, name, tmp))
        if WINDOWS:
            attempt(name, "idle connected clients", lambda: idle_connections(binary, name))
        for mode in ("write", "sync"):
            attempt(name, f"tcp-{mode}-reopen", lambda: wal_control(binary, name, tmp, mode))

    peer = "garnet" if WINDOWS else "valkey"
    peer_exe = attempt(peer, "prepare peer", lambda: peer_binary(tmp))
    if peer_exe:
        servers[peer] = peer_exe
        record(peer=peer, version="2.2.15" if WINDOWS else "9.2.1",
               binary_sha256=hashlib.sha256(peer_exe.read_bytes()).hexdigest())
    # This repository already pins Kevy in acceptance/Cargo.lock. Use its
    # separate workspace and ship no competitor dependency in the service.
    acceptance = tmp / "main/acceptance"
    (acceptance / "examples").mkdir(exist_ok=True)
    shutil.copyfile(ROOT / "research/native-io/kevy.rs", acceptance / "examples/kevy_io_probe.rs")
    kevy_target = tmp / "build-kevy"
    log = OUT / "kevy-embedded-build.log"
    with log.open("w") as output:
        result = sp.run(["cargo", "build", "--release", "--locked", "--example", "kevy_io_probe",
                         "--target-dir", str(kevy_target)], cwd=acceptance,
                        stdout=output, stderr=sp.STDOUT)
    if result.returncode:
        diagnostic = log.read_text(errors="replace")[-1600:]
        record(version="kevy-embedded", build="failed", error=diagnostic)
        if LINUX:
            FAILURES.append({"kevy-embedded-build": diagnostic})
    else:
        exe = (kevy_target / "release/examples/kevy_io_probe").with_suffix(EXE)
        probes["kevy-embedded"] = exe
        record(version="kevy-embedded", release="7.0.0", sync="AppendFsync::Always",
               sha256=hashlib.sha256(exe.read_bytes()).hexdigest())
    rng = random.Random(49103)
    order = list(servers)
    rng.shuffle(order)
    for r in range(rounds):
        offset = r % max(1, len(order))
        for name in order[offset:] + order[:offset]:
            client = probes["candidate"] or probes["main"]
            if client:
                attempt(name, f"tcp-get round {r}", lambda: bench(servers[name], name, client, r))
            if sys.platform == "darwin":
                attempt(name, f"connection churn round {r}",
                        lambda: connection_churn(servers[name], name, r))
            if name not in ("garnet", "valkey"):
                if client:
                    attempt(name, f"limit=1 tcp-get round {r}",
                            lambda: bench(servers[name], name, client, r, limit=1))
                for mode in ("write", "sync"):
                    path = tmp / f"dur-{name}-{mode}-{r}"
                    attempt(name, f"tcp-{mode} round {r}",
                            lambda: durable_panel(servers[name], name, path, mode, r))
        embedded_order = list(probes)
        offset = r % len(embedded_order)
        for name in embedded_order[offset:] + embedded_order[:offset]:
            if probe := probes[name]:
                modes = ("memory", "sync") if name == "kevy-embedded" else ("memory", "write", "sync")
                for mode in modes:
                    path = tmp / f"emb-{name}-{mode}-{r}"
                    try:
                        row = embedded(probe, mode, path)
                    except Exception as error:
                        detail = dict(version=name, round=r, mode=mode, status="failed", error=str(error))
                        record(**detail)
                        if name == "candidate" or not WINDOWS:
                            FAILURES.append(detail)
                    else:
                        record(version=name, round=r, mode=mode, **row)



if __name__ == "__main__":
    if sys.argv[1:2] == ["--deny-ring-run"]:
        deny_ring_and_exec(sys.argv[2:])
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", required=True)
    parser.add_argument("--rounds", type=int, default=4)
    args = parser.parse_args()
    record(os=platform.platform(), cpu=platform.processor(), logical_cpus=psutil.cpu_count(),
           toolchain=sp.check_output(["rustc", "-Vv"], text=True), peer_transport="native loopback TCP")
    # GitHub runner temp resides on disk; local callers may set TMPDIR to their WAL volume.
    with tempfile.TemporaryDirectory(prefix="native-io-", dir=os.getenv("RUNNER_TEMP")) as directory:
        study(Path(directory), args.base, args.rounds)
    if FAILURES:
        raise SystemExit(f"{len(FAILURES)} failed controls/windows; details in results.jsonl")
