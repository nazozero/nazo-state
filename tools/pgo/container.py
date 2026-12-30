"""Check each loaded image through Docker's bridge with mutual TLS."""
from contextlib import closing
import json
from pathlib import Path
import ssl
import subprocess
import sys
from tempfile import TemporaryDirectory

from distribute import HOST, OK, Peer, authority, identity
from topology import free_port, wait_for


def verify(image, platforms):
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        ctx = ssl.create_default_context(cafile=authority(root))
        ctx.load_cert_chain(*identity(root, "client", HOST))
        cert, key = identity(root, "server", HOST)
        # Mount only the server credentials. The image runs as UID 65532.
        key.chmod(0o644)
        mounts = [arg for path in (cert, key, root / "ca.crt")
                  for arg in ("-v", f"{path}:/{path.name}:ro")]
        for platform in platforms.split(","):
            # The bridge run overrides CMD, so check the no-argument entry separately.
            config = json.loads(subprocess.check_output([
                "docker", "image", "inspect", "--platform", platform, "--format", "{{json .Config}}", image,
            ]))
            assert config["Entrypoint"] == ["/nazo-state-server"] and not config.get("Cmd"), config
            port = free_port()
            container = subprocess.check_output([
                "docker", "run", "-d", "--pull=never", "--platform", platform,
                "-p", f"{HOST}:{port}:6379", *mounts, image, "0.0.0.0:6379", "/data",
                "--tls-cert-file", "/server.crt", "--tls-key-file", "/server.key",
                "--tls-ca-cert-file", "/ca.crt",
            ], text=True).strip()
            try:
                with closing(wait_for(lambda: Peer(port, ctx))) as c:
                    assert c.request("CONFIG", "GET", "maxclients") == [
                        "*", [["$", b"maxclients".hex()], ["$", b"10000".hex()]]
                    ]
                    assert c.request("SET", "platform", platform) == OK
                    assert c.request("NZSYNC") == OK
                print(f"{platform} passed bridge, mTLS and WAL checks")
            finally:
                subprocess.run(["docker", "logs", container])
                subprocess.run(["docker", "rm", "-f", container], check=True)


if __name__ == "__main__":
    verify(*sys.argv[1:])
