"""Optional first intake of an existing, isolated official Redis/Valkey source.

Only the deployment owner runs this command. Successful intake retires the source
container through its configured --rm lifecycle; its named data volume survives.
"""

import json
import re
import shutil
import subprocess
import tarfile
import time
from pathlib import Path

from migration import (
    add,
    compare,
    identity,
    lease,
    now,
    read_rows,
    require,
    save_state,
    syncdir,
)

IMAGES = {
    "redis": "redis@sha256:56a1737794e36c3ebe8a4544a8ab421af3ab1a6488fb2238aec228c404933fed",
    "valkey": "valkey/valkey@sha256:169567d6288e5f08aa141847c0c3e0864a32e727682ca6f052a20567c7103ef8",
}

# One bounded logical observation on the legacy server. Hex preserves NULs in
# docker exec output. Lua numbers cannot represent every i64 expiry exactly.
CAPTURE = """
if redis.call('DBSIZE')>32 then return redis.error_reply('key budget') end
local function hex(s)
  return (s:gsub('.',function(c) return string.format('%02x',string.byte(c)) end))
end
local result={}
local bytes=0
for _,k in ipairs(redis.call('KEYS','*')) do
  if #k>128 or redis.call('TYPE',k).ok~='string' or redis.call('STRLEN',k)>4096 then
    return redis.error_reply('unsupported type or record size')
  end
  local v=redis.call('GET',k)
  local t=redis.call('PEXPIRETIME',k)
  if t>9007199254740991 or t< -1 then return redis.error_reply('expiry range') end
  bytes=bytes+#k+#v
  if bytes>65536 then return redis.error_reply('dataset budget') end
  table.insert(result,{hex(k),hex(v),string.format('%.0f',t)})
end
return result
"""


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True).strip()


def inspect(*ids):
    return json.loads(docker("inspect", *ids))


def copy_volume(image, volume, dest):
    # Stream only regular files/dirs from the old engine, retaining the original volume.
    # No host mounts, links, archive extraction metadata, or unbounded temporary tar files.
    cmd = [
        "docker",
        "run",
        "--rm",
        "--network",
        "none",
        "--read-only",
        "--mount",
        f"type=volume,src={volume},dst=/data,readonly",
        "--entrypoint",
        "tar",
        image,
        "-C",
        "/data",
        "-cf",
        "-",
        ".",
    ]
    with subprocess.Popen(cmd, stdout=subprocess.PIPE) as proc:
        size = 0
        seen = set()
        try:
            with tarfile.open(fileobj=proc.stdout, mode="r|") as archive:
                for item in archive:
                    name = Path(item.name)
                    require(
                        not name.is_absolute()
                        and ".." not in name.parts
                        and name not in seen,
                        "invalid volume member",
                    )
                    seen.add(name)
                    size += item.size
                    require(
                        len(seen) <= 256 and size <= 64 * 1024 * 1024,
                        "cold volume exceeds intake budget",
                    )
                    target = dest / name
                    if item.isdir():
                        target.mkdir(exist_ok=True)
                    else:
                        require(
                            item.isfile() and not item.issparse(),
                            "unsupported volume member",
                        )
                        with target.open("xb") as out:
                            shutil.copyfileobj(archive.extractfile(item), out)
            proc.stdout.close()
            require(proc.wait() == 0, "volume reader failed")
        finally:
            if proc.poll() is None:
                proc.kill()
    require(
        (dest / "appendonlydir/appendonly.aof.manifest").is_file(),
        "missing expected AOF manifest",
    )


def intake(root, kind, container, domain):
    require(kind in IMAGES, "Docker intake supports Redis or Valkey only")
    source = inspect(container)[0]
    cid = source["Id"]
    image = IMAGES[kind]
    cfg, host = source["Config"], source["HostConfig"]
    require(
        image in inspect(source["Image"])[0]["RepoDigests"], "unqualified source image"
    )
    require(
        source["State"]["Running"]
        and not source["State"]["Paused"]
        and host["AutoRemove"]
        and host["RestartPolicy"]["Name"] in ("", "no")
        and host["NetworkMode"] == "none"
        and not host["PortBindings"],
        "requires isolated running --rm source, no restart or published ports",
    )
    options = ["--appendonly", "yes", "--appendfsync", "always", "--databases", "1"]
    normal = cfg["Entrypoint"] == inspect(source["Image"])[0]["Config"][
        "Entrypoint"
    ] and cfg["Cmd"] == [kind + "-server", *options]
    bare = (
        cfg["Entrypoint"] == ["/usr/local/bin/" + kind + "-server"]
        and cfg["Cmd"] == options
    )
    require(normal or bare, "unqualified source entrypoint or configuration")
    mounts = source["Mounts"]
    require(
        len(mounts) == 1
        and mounts[0]["Type"] == "volume"
        and mounts[0]["Destination"] == "/data"
        and mounts[0]["RW"],
        "requires exactly one named data volume",
    )
    volume = mounts[0]["Name"]
    # Docker removes anonymous volumes on --rm. Require a human-named local volume.
    require(
        re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", volume)
        and not re.fullmatch(r"[0-9a-f]{64}", volume),
        "anonymous volume",
    )
    vol = json.loads(docker("volume", "inspect", volume))[0]
    require(
        vol["Driver"] == "local" and not vol["Options"], "nonlocal or redirected volume"
    )

    def peers():
        owners = set(
            docker(
                "ps", "-aq", "--no-trunc", "--filter", "volume=" + volume
            ).splitlines()
        )
        require(owners <= {cid}, "volume shared with another container")
        others = set(docker("ps", "-aq", "--no-trunc").splitlines()) - {cid}
        if others:
            modes = docker(
                "inspect",
                "--format",
                "{{.HostConfig.NetworkMode}} {{.HostConfig.PidMode}}",
                *sorted(others),
            )
            for ns in modes.split():
                if ns.startswith("container:"):
                    target = ns.split(":", 1)[1]
                    require(
                        target != source["Name"].lstrip("/")
                        and not cid.startswith(target),
                        "shared source namespace",
                    )

    peers()
    cli = kind + "-cli"

    def query(*args):
        return docker("exec", cid, cli, "--raw", *args)

    # Validate effective settings too: the running admin might have used CONFIG SET.
    for key, expected in {
        "appendonly": "yes",
        "appendfsync": "always",
        "databases": "1",
        "dir": "/data",
        "appenddirname": "appendonlydir",
        "appendfilename": "appendonly.aof",
        "maxmemory": "0",
        "aof-load-truncated": "yes",
    }.items():
        require(
            query("CONFIG", "GET", key).splitlines() == [key, expected],
            "unexpected running setting: " + key,
        )
    require(
        query("ROLE").splitlines()[0] == "master"
        and "connected_slaves:0" in query("INFO", "replication"),
        "replication outside contract",
    )
    modules = json.loads(docker("exec", cid, cli, "--json", "MODULE", "LIST"))
    builtin = {"redis": ("vectorset", ""), "valkey": ("lua", "lua")}[kind]
    require(
        all((m["name"], m["path"]) == builtin and not m["args"] for m in modules)
        and "cluster_enabled:0" in query("INFO", "cluster"),
        "module or cluster",
    )
    # No writable application socket outside this namespace. Require that no app process
    # remains inside and no already-connected client is waiting to mutate the database.
    processes = docker("top", cid, "-eo", "pid,comm").splitlines()[1:]
    require(
        processes
        and all(
            p.split(maxsplit=1)[1] in (kind + "-server", "tini") for p in processes
        ),
        "source application still running",
    )
    require(len(query("CLIENT", "LIST").splitlines()) == 1, "undrained source clients")
    observed = json.loads(docker("exec", cid, cli, "--json", "EVAL_RO", CAPTURE, "0"))
    require(isinstance(observed, list), "unsupported source state")
    expected = {}
    for k, v, t in observed:
        add(expected, bytes.fromhex(k), bytes.fromhex(v), None if t == "-1" else int(t))
    require(expected.keys() <= domain, "unlisted live source key")
    require(
        int(docker("exec", cid, "du", "-sb", "/data").split()[0]) <= 64 * 1024 * 1024,
        "cold volume budget",
    )
    root.mkdir(mode=0o700)
    syncdir(root.parent)
    with lease(root, True) as fd:
        dest = root / "g-initial"
        dest.mkdir()
        # Persist the recovery identity before asking the original daemon to exit.
        state = dict(
            phase="intake-in-progress",
            kind=kind,
            name=dest.name,
            container=cid,
            volume=volume,
            image=image,
        )
        save_state(root, state)
        with subprocess.Popen(
            ["docker", "wait", cid], stdout=subprocess.PIPE, text=True
        ) as wait:
            try:
                peers()
                docker("stop", "--timeout", "30", cid)
                require(
                    wait.communicate(timeout=30)[0].strip() == "0"
                    and wait.returncode == 0,
                    "unclean source exit",
                )
            finally:
                if wait.poll() is None:
                    wait.kill()
        # Auto-removal can follow process exit asynchronously.
        for _ in range(100):
            if not docker("ps", "-aq", "--no-trunc", "--filter", "id=" + cid):
                break
            time.sleep(0.05)
        else:
            raise ValueError("source container identity has not retired")
        peers()
        copy_volume(image, volume, dest)
        before = now()
        actual = read_rows(kind, dest, domain, fd)
        compare(expected, actual, before, now())
        state.update(phase="clean", digest=identity(dest, sync=True))
        save_state(root, state)
        return state
