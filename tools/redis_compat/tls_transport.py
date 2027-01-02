"""Exercise the real TLS listener, peer clients and cluster bus using ephemeral identities."""
from contextlib import ExitStack, closing
from pathlib import Path
import secrets
import socket
import ssl
import subprocess
import sys
import tempfile
import time

from topology import free_port, wait_for
from wire import Connection

if not __debug__:
    raise SystemExit("TLS acceptance requires Python assertions")

HOST = "127.0.0.1"
OK = ["+", "OK"]


def identity(root, name, ip, *, rsa=False):
    def openssl(*args):
        subprocess.run(["openssl", *args], cwd=root, check=True, stdout=subprocess.DEVNULL)

    key, cert = name + ".key", name + ".crt"
    algorithm = ["rsa:2048"] if rsa else ["ec", "-pkeyopt", "ec_paramgen_curve:P-256"]
    openssl("req", "-new", "-newkey", *algorithm,
            "-nodes", "-subj", "/CN=" + name, "-keyout", key, "-out", name + ".csr")
    extensions = root / "ext"
    extensions.write_text(f"subjectAltName=IP:{ip}\nextendedKeyUsage=serverAuth,clientAuth\n")
    openssl("x509", "-req", "-in", name + ".csr", "-CA", "ca.crt", "-CAkey", "ca.key",
            "-CAcreateserial", "-days", "1", "-extfile", "ext", "-out", cert)
    return root / cert, root / key


class Peer(Connection):
    def __init__(self, port, context):
        self.port = port
        self.observations = None
        with socket.create_connection((HOST, port), timeout=10) as tcp:
            self.sock = context.wrap_socket(tcp, server_hostname=HOST)
        self.reader = self.sock.makefile("rb")


def authority(root):
    ca = root / "ca.crt"
    subprocess.run(["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt",
                    "ec_paramgen_curve:P-256", "-nodes", "-subj", "/CN=" + root.name,
                    "-addext", "keyUsage=critical,keyCertSign,cRLSign", "-days", "1", "-keyout", root / "ca.key", "-out", ca], check=True)
    return ca


def run(binary, root, stack):
    ca = authority(root)
    clients = root / "clients"
    clients.mkdir()
    client_ca = authority(clients)
    app = ssl.create_default_context(cafile=ca)
    app.load_cert_chain(*identity(clients, "app", HOST))
    node = identity(root, "node", HOST)
    wrong = identity(root, "wrong", "127.0.0.2")
    ctx = ssl.create_default_context(cafile=ca)
    ctx.load_cert_chain(*node)
    anonymous = ssl.create_default_context(cafile=ca)

    def start(*extra, credentials=node, bind=HOST, cleanup=stack):
        port = free_port()
        args = [binary, f"{bind}:{port}", "64", *extra]
        if credentials:
            args.extend(["--tls-cert-file", credentials[0], "--tls-key-file", credentials[1],
                         "--tls-ca-cert-file", ca])
        proc = subprocess.Popen(args, cwd=root, stdout=subprocess.DEVNULL)
        cleanup.callback(proc.wait, 10)
        cleanup.callback(proc.terminate)
        for _ in range(500):
            assert proc.poll() is None
            try:
                with socket.create_connection((HOST, port)):
                    return port
            except ConnectionRefusedError:
                time.sleep(.01)
        raise TimeoutError("TLS startup")

    def peer(port, context=ctx):
        return stack.enter_context(closing(Peer(port, context)))

    def rejected(port, context):
        try:
            peer(port, context).request("PING")
        except (EOFError, ssl.SSLError, ConnectionResetError, BrokenPipeError):
            return
        raise AssertionError("unexpected TLS acceptance")

    for invalid in (["--tls-cert-file", node[0]],
                    ["--tls-ca-cert-file", ca, "--tls-cert-file", node[0], "--tls-key-file", wrong[1]]):
        probe = subprocess.run([binary, f"{HOST}:{free_port()}", "4", *invalid],
                               capture_output=True, cwd=root, timeout=5)
        assert probe.returncode != 0, "invalid certificate configuration accepted"
    # Keep wildcard listeners authenticated and close them after each check.
    for mode in (None, "no", "optional", "yes"):
        password = secrets.token_hex(16)
        flags = [] if mode is None else ["--tls-auth-clients", mode]
        with ExitStack() as scope:
            port = start("--requirepass", password, *flags, bind="0.0.0.0",
                         credentials=node if mode else None, cleanup=scope)
            if mode == "yes":
                rejected(port, anonymous)
            client = Connection(port) if mode is None else Peer(port, ctx if mode == "yes" else anonymous)
            with closing(client):
                assert client.request("AUTH", password) == OK
                assert client.request("PING") == ["+", "PONG"]

    rsa = identity(root, "rsa", HOST, rsa=True)
    assert peer(start(credentials=rsa)).request("PING") == ["+", "PONG"]
    optional = start("--tls-auth-clients", "optional")
    assert peer(optional, anonymous).request("PING") == ["+", "PONG"]
    assert peer(optional).request("PING") == ["+", "PONG"]
    rejected(optional, app)
    # No CLI TLS option. A real config must select the provider on its own.
    only_file = root / "only-file.conf"
    only_file.write_text(f"tls-cert-file {node[0]}\ntls-key-file {node[1]}\ntls-ca-cert-file {ca}\n")
    assert peer(start("--config", only_file, credentials=None)).request("PING") == ["+", "PONG"]
    config = root / "tls.conf"
    directive = "tls-client-ca-cert-file clients/ca.crt"
    config.write_text(directive + "\n")
    configured = peer(start("--config", config), app)
    assert configured.request("CONFIG", "REWRITE") == OK
    assert directive in config.read_text().splitlines()
    port = start(root / "db", "--appendfsync", "always")
    rejected(port, anonymous)
    with socket.create_connection((HOST, port), timeout=3) as sock:
        sock.sendall(b"PING\r\n")
        try:
            assert sock.recv(64) == b""
        except ConnectionResetError:
            pass
    primary = peer(port)
    assert primary.sock.version() == "TLSv1.3"
    assert primary.request("PING") == ["+", "PONG"]
    value = bytes(range(256)) * 2048
    assert primary.request("SET", "binary", value) == OK
    assert primary.request("GET", "binary") == ["$", value.hex()]
    slow = peer(port)
    slow.sock.sendall(b"*2\r\n$3\r\nGET\r\n$6\r\nbinary\r\n" * 16 + b"*1\r\n$4\r\nQUIT\r\n")
    time.sleep(.05)
    assert primary.request("PING") == ["+", "PONG"]
    for _ in range(16):
        assert slow.read() == ["$", value.hex()]
    assert slow.read() == OK
    # Fill the send queue before a locally committed SET, GET and QUIT.
    # On Linux loopback, 43 preceding replies can put the final TLS record
    # across the send limit. Other socket sizes must also deliver a clean close.
    buffered = start(root / "buffered", "--appendfsync", "everysec", "--ack-after-write", "yes")
    tail = b"x" * 60000
    writer = peer(buffered)
    assert writer.request("SET", "tail", tail) == OK
    closing_peer = peer(buffered)
    closing_peer.sock.suppress_ragged_eofs = False
    closing_peer.sock.sendall(b"GET tail\r\n" * 43 + b"SET k 1\r\nGET tail\r\nQUIT\r\n")
    time.sleep(.05)
    for _ in range(43):
        assert closing_peer.read() == ["$", tail.hex()]
    assert closing_peer.read() == OK
    assert closing_peer.read() == ["$", tail.hex()]
    assert closing_peer.read() == OK
    assert closing_peer.reader.read(1) == b""
    # close_notify can arrive in the same TCP read as the short last record.
    # No TCP FIN or application reply will wake the reactor a second time.
    silent = peer(buffered)
    silent.sock.sendall(b"CLIENT REPLY OFF\r\nSET marker " + b"x" * 32768 + b"\r\n")
    silent.sock.unwrap().close()
    assert writer.request("STRLEN", "marker") == [":", "32768"]
    assert primary.request("HELLO", 3)[0] == "%"
    primary.sock.sendall(b"*1\r\n$4\r\nPING\r\n" * 2048)
    for _ in range(2048):
        assert primary.read() == ["+", "PONG"]
    replica = peer(start("--replicaof", HOST, str(port)))
    wait_for(lambda: replica.request("GET", "binary") == ["$", value.hex()])
    assert primary.request("SET", "delta", "v") == OK
    wait_for(lambda: replica.request("GET", "delta") == ["$", "76"])
    sentinel = peer(start("--sentinel", "--sentinel-config-file", root / "sentinel.json"))
    assert sentinel.request("SENTINEL", "MONITOR", "group", HOST, port, 1) == OK
    wait_for(lambda: len(sentinel.request("SENTINEL", "REPLICAS", "group")[1]) == 1)
    print("Sentinel discovered replica over TLS")
    dest = peer(start("--tls-auth-clients", "no"), anonymous)
    assert primary.request("MIGRATE", HOST, start(credentials=wrong), "delta", 0, 3000)[0] == "-"
    assert primary.request("GET", "delta") == ["$", "76"]
    assert primary.request("MIGRATE", HOST, dest.port, "delta", 0, 3000) == OK
    assert dest.request("GET", "delta") == ["$", "76"]
    print("TLS 1.3, mTLS, RESP2/3, durable writes, pipelines, replication and MIGRATE passed")

    strict = start("--tls-hybrid", "require")
    assert primary.request("SET", "hybrid", "ok") == OK
    assert primary.request("MIGRATE", HOST, strict, "hybrid", 0, 5000, "COPY") == OK
    classical = ssl.create_default_context(cafile=ca)
    classical.load_cert_chain(*node)
    classical.set_ecdh_curve("X25519")
    assert peer(port, classical).request("PING") == ["+", "PONG"]
    rejected(strict, classical)
    if ssl.OPENSSL_VERSION_INFO >= (3, 5):
        result = subprocess.run(["openssl", "s_client", "-connect", f"{HOST}:{strict}",
                                 "-groups", "X25519MLKEM768", "-cert", node[0], "-key", node[1],
                                 "-CAfile", ca, "-verify_return_error", "-verify_ip", HOST, "-brief", "-ign_eof"],
                                input=b"PING\r\nQUIT\r\n", capture_output=True, timeout=10)
        assert b"X25519MLKEM768" in result.stderr and b"+PONG" in result.stdout, result
        print("X25519MLKEM768 negotiated with OpenSSL")

    nodes = []
    for index in range(2):
        bus = free_port()
        nodes.append((peer(start("--cluster-enabled", "yes", "--cluster-port", str(bus),
                                 "--tls-client-ca-cert-file", client_ca,
                                 "--cluster-config-file", f"node{index}.conf")), bus))
    (a, _), (b, bus) = nodes
    rejected(bus, anonymous)
    rejected(bus, app)
    assert a.request("CLUSTER", "MEET", HOST, b.port, bus) == OK
    wait_for(lambda: all(len(c.request("CLUSTER", "LINKS")[1]) >= 2 for c in (a, b)))
    assert a.request("CLUSTER", "ADDSLOTSRANGE", 0, 8191) == OK
    assert b.request("CLUSTER", "ADDSLOTSRANGE", 8192, 16383) == OK
    wait_for(lambda: a.request("SET", "bar", value) == OK)
    slot = int(a.request("CLUSTER", "KEYSLOT", "bar")[1])
    wait_for(lambda: b.request("GET", "bar")[1].startswith("MOVED"))
    task = b.request("CLUSTER", "MIGRATION", "IMPORT", slot, slot)
    assert task[0] == "$", task
    wait_for(lambda: b.request("GET", "bar") == ["$", value.hex()])
    print("Authenticated cluster links and slot migration passed")
    assert a.request("FT.CREATE", "idx", "PREFIX", 1, "doc:", "SCHEMA", "body", "TEXT") == OK
    assert b.request("HSET", "doc:{foo}", "body", "transport") == [":", "1"]
    wait_for(lambda: a.request("FT.SEARCH", "idx", "transport", "NOCONTENT") ==
             ["*", [[":", "1"], ["$", b"doc:{foo}".hex()]]])
    assert b.request("TS.ADD", "ts:{foo}", 1, 7, "LABELS", "site", "peer")[0] == ":"
    # Native shards serve the query without requiring Lua.
    labels = a.request("TS.QUERYINDEX", "site=peer")
    assert labels == ["*", [["$", b"ts:{foo}".hex()]]], labels
    print("Distributed search and native time-series queries passed")
    if len(sys.argv) > 2 and sys.argv[2] != "--bundle":
        redis_port = free_port()
        redis = subprocess.Popen([sys.argv[2], "--bind", HOST, "--port", "0",
                                  "--tls-port", str(redis_port), "--tls-cert-file", node[0],
                                  "--tls-key-file", node[1], "--tls-ca-cert-file", ca],
                                 cwd=root, stdout=subprocess.DEVNULL)
        stack.callback(redis.wait, 10)
        stack.callback(redis.terminate)
        wait_for(lambda: peer(redis_port).request("PING") == ["+", "PONG"])
        assert a.request("TIMESERIES.CLUSTERSET", "HASHFUNC", "CRC16", "NUMSLOTS", 16384,
                         "MYID", "1", "RANGES", 2, "SHARD", "1", "SLOTRANGE", 0, 8191,
                         "ADDR", f"@{HOST}:{a.port}", "MASTER", "SHARD", "2", "SLOTRANGE",
                         8192, 16383, "ADDR", f"@{HOST}:{redis_port}", "MASTER") == OK
        labels = a.request("TS.QUERYINDEX", "site=peer")
        assert labels == ["*", []], labels
        print("Time-series EVAL_RO over mTLS to Redis passed")


def check_bundle(entry, root, companion):
    # With no companion installed, a plain config must still work. An option
    # value resembling a TLS directive must not trigger a handoff.
    config = root / "plain.conf"
    config.write_text("# tls-cert-file ignored\n")
    port = free_port()
    args = [entry, f"{HOST}:{port}", "8", "--config", config]
    with subprocess.Popen([*args, "--requirepass", "--tls-key-file"], cwd=root) as proc:
        try:
            def ready():
                assert proc.poll() is None
                try:
                    with closing(Connection(port)) as client:
                        return client.request("AUTH", "--tls-key-file") == OK
                except ConnectionRefusedError:
                    return False
            wait_for(ready)
        finally:
            proc.terminate()

    def refused(cmd):
        result = subprocess.run(cmd, cwd=root, capture_output=True, timeout=5)
        assert result.returncode != 0, "expected fail-closed startup"

    refused([*args, "--tls-cert-file", "missing"])
    # Simulate a file that lost its TLS settings between selection and exec.
    refused([companion, "--require-tls", *args[1:]])


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp, ExitStack() as cleanup:
        binary = Path(sys.argv[1]).resolve()
        if sys.argv[2:] == ["--bundle"]:
            import shutil
            entry = Path(temp) / binary.name
            shutil.copy2(binary, entry)
            companion = binary.with_name("nazo-state-server-tls")
            check_bundle(entry, Path(temp), companion)
            shutil.copy2(companion, Path(temp) / companion.name)
            binary = entry
        run(binary, Path(temp), cleanup)
