"""Compare non-mutating queued SCRIPT EXISTS with Redis 8.12."""
from contextlib import closing
from hashlib import sha1

from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection


def exercise(port, version):
    rows = []
    with closing(Connection(port, version)) as client, closing(Connection(port, version)) as peer:
        def row(label, *args):
            result = client.request(*args)
            rows.append((label, result))
            return result

        cached = b"return 123"
        pending = b"return 987"
        later = b"return 654"
        warm, cold, external = (sha1(source).hexdigest() for source in (cached, pending, later))
        row("load warm digest", "SCRIPT", "LOAD", cached)
        row("begin scoped-key transaction", "MULTI")
        row("queue cache read before eval", "SCRIPT", "EXISTS", warm, cold, "not-a-digest")
        row("queue first eval", "EVAL", pending, 0)
        row("queue cache read after eval", "sCrIpT", "eXiStS", cold, warm)
        row("queue key write to also exercise row scope", "SET", "oracle:exists", "1")
        row("one snapshot per child in queue order", "EXEC")
        row("standalone check shares cache", "SCRIPT", "EXISTS", cold, warm)

        row("begin whole-store transaction", "MULTI")
        row("queue whole-store command", "DBSIZE")
        row("queue multiple digest query", "SCRIPT", "EXISTS", cold, external, cold)
        rows.append(("peer fills cache before EXEC", peer.request("SCRIPT", "LOAD", later)))
        row("reads cache at execution, not at enqueue", "EXEC")

        row("watch missing key", "WATCH", "oracle:exists:watched")
        row("begin watched transaction", "MULTI")
        row("queue cache probe before aborted EXEC", "SCRIPT", "EXISTS", warm)
        rows.append(("peer changes watched key", peer.request("SET", "oracle:exists:watched", "1")))
        row("WATCH abort remains null", "EXEC")

        row("begin malformed transaction", "MULTI")
        row("missing digest is arity error at queue time", "SCRIPT", "EXISTS")
        row("still queue ordinary read", "GET", "oracle:exists")
        row("queued arity error aborts EXEC", "EXEC")
        row("standalone missing digest uses same arity", "SCRIPT", "EXISTS")

        row("configure a cache-only caller", "ACL", "SETUSER", "cache-only", "on",
            ">fixture", "-@all", "+multi", "+exec", "+script|exists")
        rows.append(("authenticate cache-only caller", peer.request("AUTH", "cache-only", "fixture")))
        rows.append(("begin limited transaction", peer.request("MULTI")))
        rows.append(("queue permitted cache probe", peer.request("SCRIPT", "EXISTS", warm)))
        rows.append(("EXEC runs permitted probe", peer.request("EXEC")))
        rows.append(("begin with permission", peer.request("MULTI")))
        rows.append(("queue before permission change", peer.request("SCRIPT", "EXISTS", warm)))
        row("revoke only cache permission", "ACL", "SETUSER", "cache-only", "-script|exists")
        result = peer.request("EXEC")
        if (result[0] == "*" and len(result[1]) == 1 and
                result[1][0][0] == "-" and result[1][0][1].startswith("NOPERM ")):
            result[1][0][1] = result[1][0][1].split(" ", 1)[0]
        rows.append(("EXEC rechecks permission before lookup", result))
    return rows


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
