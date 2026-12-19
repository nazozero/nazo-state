"""Portable administration behavior and separately scoped live diagnostics.

No diagnostic value is replaced in the evidence. Clock and allocator values
are checked against explicit bounds or response schemas, never byte equality.
Those checks do not qualify the server's accounting accuracy or full behavior.
"""
import math


def cases(version):
    prefix = f"p{version}/administration/"
    yield "latency monitoring disabled", ["LATENCY", "DOCTOR"]
    for request in (
        ["COMMAND", "COUNT"],
        ["COMMAND", "DOCS", "GET", "SELECT"],
        ["COMMAND", "GETKEYS", "MSET", "a", 1, "b", 2],
        ["COMMAND", "GETKEYSANDFLAGS", "MSET", "a", 1, "b", 2],
        ["COMMAND", "GETKEYS", "PING"], ["COMMAND", "GETKEYS", "MSET", "a"],
        ["COMMAND", "GETKEYS", "not-a-command", "key"],
    ):
        yield ("command documentation maps" if request[:2] == ["COMMAND", "DOCS"]
               else "command metadata and dynamic key extraction"), request
    yield "command key specification maps", ["COMMAND", "INFO", "GET", "SET", "LPUSH", "unknown-command"]
    for request in (["COMMAND", "LIST", "FILTERBY", "PATTERN", "FT.SUG*"],
                    ["ACL", "CAT"], ["ACL", "USERS"]):
        yield "administration unordered names", request
    for request in (
        ["ACL", "WHOAMI"], ["ACL", "GETUSER", "default"], ["ACL", "GETUSER", "missing-user"],
        ["ACL", "DRYRUN", "default", "GET", prefix + "key"],
        ["ACL", "DRYRUN", "missing-user", "GET", prefix + "key"],
        ["CONFIG", "GET", "databases"], ["CONFIG", "GET", "timeout"],
        ["CONFIG", "SET", "timeout", 17], ["CONFIG", "GET", "timeout"],
        ["CONFIG", "SET", "timeout", 0], ["CONFIG", "GET", "timeout"],
        ["CONFIG", "SET", "vset-force-single-threaded-execution", "yes"],
        ["CONFIG", "GET", "vset-force-single-threaded-execution"],
        ["CONFIG", "SET", "vset-force-single-threaded-execution", "no"],
        ["CONFIG", "SET", "timeout", -1], ["CONFIG", "GET", "timeout"],
        ["CONFIG", "SET", "unknown-option", 1], ["CONFIG", "GET", "unknown-option"],
        ["CONFIG", "RESETSTAT"], ["CONFIG", "REWRITE"],
    ):
        yield "server configuration and authorization", request
    # A separate, empty logical database makes exact DBSIZE and SWAPDB results
    # independent of the large data-type scenarios preceding this block.
    for request in (
        ["SELECT", 12], ["FLUSHDB"], ["DBSIZE"], ["RANDOMKEY"],
        ["SET", prefix + "a", "left"], ["RANDOMKEY"],
        ["HSET", prefix + "h", "field", "value"], ["DBSIZE"],
        ["SELECT", 13], ["FLUSHDB"], ["SET", prefix + "a", "right"],
        ["SWAPDB", 12, 13], ["GET", prefix + "a"], ["HGET", prefix + "h", "field"],
        ["DBSIZE"], ["SELECT", 12], ["GET", prefix + "a"], ["DBSIZE"],
        ["SWAPDB", 12, 12], ["SWAPDB", -1, 12], ["SWAPDB", 12, 16],
        ["FLUSHDB"], ["SELECT", 13], ["FLUSHDB"], ["SELECT", 0],
    ):
        yield "database size and atomic database swap", request
    for request in (
        ["DISCARD"], ["UNWATCH"], ["WATCH", prefix + "discard"], ["UNWATCH"],
        ["MULTI"], ["SET", prefix + "discard", "not-published"], ["DISCARD"],
        ["GET", prefix + "discard"], ["HIMPORT", "DISCARDALL"],
    ):
        yield "discarded session changes and watches", request
    for request in (
        ["SLOWLOG", "RESET"], ["SLOWLOG", "LEN"], ["SLOWLOG", "GET", 0],
        ["SLOWLOG", "GET", "bad"], ["LATENCY", "LATEST"],
        ["LATENCY", "HISTORY", "command"], ["LATENCY", "RESET", "command"],
        ["LATENCY", "HISTORY", "no-such-event"], ["LATENCY", "GRAPH", "no-such-event"],
        ["MEMORY", "USAGE", prefix + "missing"], ["MEMORY", "PURGE"],
        ["OBJECT", "ENCODING", prefix + "missing"],
        ["SET", prefix + "object", "value"], ["OBJECT", "REFCOUNT", prefix + "object"],
        ["OBJECT", "FREQ", prefix + "object"],
        ["HOTKEYS", "RESET"], ["HOTKEYS", "GET"],
        ["HOTKEYS", "START", "METRICS", 2, "CPU", "NET"],
        ["GET", prefix + "object"], ["HOTKEYS", "STOP"], ["HOTKEYS", "RESET"],
        ["HOTKEYS", "GET"], ["TRIMSLOTS", "RANGES", 1, 0, 16383],
        ["MODULE", "LIST"], ["MODULE", "UNLOAD", "no-such-module"],
        ["RESTORE-ASKING", prefix + "restore", 0, "invalid-rdb"],
        ["DEL", prefix + "object"],
    ):
        yield ("module registry metadata" if request[:2] == ["MODULE", "LIST"]
               else "administration observable state and errors"), request
    yield "server clock bounds", ["TIME"]
    for section in ("SERVER", "CLIENTS", "MEMORY", "PERSISTENCE", "STATS", "REPLICATION", "CPU", "CLUSTER", "KEYSPACE"):
        yield "server INFO schema", ["INFO", section]
    yield "server diagnostic numeric schema", ["MEMORY", "STATS"]
    yield "server latency histogram contract", ["LATENCY", "HISTOGRAM", "GET"]


def info_fields(reply):
    if reply[0] not in ("$", "=") or reply[1] is None:
        raise ValueError("INFO must return a bulk or verbatim string")
    value = bytes.fromhex(reply[1])
    if reply[0] == "=":
        if not value.startswith(b"txt:"):
            raise ValueError("INFO verbatim format must be txt")
        value = value[4:]
    if value and not value.endswith(b"\r\n"):
        raise ValueError("INFO lines must end with CRLF")
    return dict(line.split(b":", 1) for line in value.splitlines() if line and not line.startswith(b"#"))


def numeric_schema(reply):
    """Names, aggregate shapes and numeric validity; not measured quantities."""
    tag, value = reply
    if tag == "%":
        return [tag, [[key, numeric_schema(item)] for key, item in value]]
    if tag == "*":
        return [tag, [numeric_schema(item) for item in value]]
    if tag in (":", ","):
        if not math.isfinite(float(value)):
            raise ValueError("nonfinite diagnostic number")
        return [tag, "number"]
    if tag == "$" and value is not None:
        raw = bytes.fromhex(value)
        try:
            number = float(raw)
        except ValueError:
            return reply
        if not math.isfinite(number):
            raise ValueError("nonfinite diagnostic number")
        return [tag, "number"]
    raise ValueError("unexpected numeric diagnostic reply")


def reply_map(reply):
    tag, values = reply
    if tag == "%":
        pairs = values
    elif tag == "*" and len(values) % 2 == 0:
        pairs = zip(values[::2], values[1::2])
    else:
        raise ValueError("diagnostic dictionary reply required")
    result = {}
    for key, value in pairs:
        name = bytes.fromhex(key[1]) if key[0] == "$" else key[1]
        if name in result:
            raise ValueError("duplicate diagnostic field")
        result[name] = value
    return result



def module_inventory(reply):
    """Capability names/versions/arguments, with implementation-owned paths."""
    if reply[0] != "*" or not isinstance(reply[1], list):
        raise ValueError("module list array required")
    inventory = {}
    for entry in reply[1]:
        fields = reply_map(entry)
        if set(fields) != {b"name", b"ver", b"path", b"args"}:
            raise ValueError("module name/version/path/arguments required")
        name, version, path, args = (fields[k] for k in (b"name", b"ver", b"path", b"args"))
        if name[0] != "$" or not name[1]:
            raise ValueError("nonempty module name bulk string required")
        identity = bytes.fromhex(name[1])
        if identity in inventory:
            raise ValueError("duplicate module name")
        if version[0] != ":" or int(version[1]) < 0:
            raise ValueError("nonnegative module version integer required")
        if path[0] != "$" or path[1] is None:
            raise ValueError("module path bulk string required")
        bytes.fromhex(path[1])
        if args[0] != "*" or not isinstance(args[1], list):
            raise ValueError("module argument array required")
        for value in args[1]:
            if value[0] != "$" or value[1] is None:
                raise ValueError("module argument bulk strings required")
            bytes.fromhex(value[1])
        # Keep aggregate and scalar RESP types exact. Registration order and
        # shared-library locations describe the backend, not a data operation.
        inventory[identity] = [entry[0], version, args]
    return inventory


def histogram_contract(reply):
    commands = reply_map(reply)
    for name, response in commands.items():
        fields = reply_map(response)
        if set(fields) != {b"calls", b"histogram_usec"} or fields[b"calls"][0] != ":":
            raise ValueError("histogram calls and buckets required")
        calls = int(fields[b"calls"][1])
        if calls < 0:
            raise ValueError("negative histogram call count")
        buckets = reply_map(fields[b"histogram_usec"])
        previous, limit = 0, 0
        for upper, count in sorted((int(key), value) for key, value in buckets.items()):
            if upper <= limit or count[0] != ":" or not previous <= int(count[1]) <= calls:
                raise ValueError("invalid cumulative histogram bucket")
            limit, previous = upper, int(count[1])
        if buckets and previous != calls:
            raise ValueError("histogram does not account for its calls")
    return set(commands)


def command_info(reply):
    """The keyspec fields are maps in RESP2 flattened-array form as well."""
    def mapping(node):
        if node[0] == "%":
            pairs = node[1]
        elif node[0] == "*" and len(node[1]) % 2 == 0:
            pairs = list(zip(node[1][::2], node[1][1::2]))
        else:
            raise ValueError("key specification map required")
        normalized = []
        for key, value in pairs:
            if key == ["$", b"flags".hex()]:
                value = [value[0], sorted(value[1], key=repr)]
            elif key in (["$", b"begin_search".hex()], ["$", b"find_keys".hex()], ["$", b"spec".hex()]):
                value = mapping(value)
            normalized.append([key, value])
        return [node[0], sorted(normalized, key=repr)]

    if reply[0] not in ("*", "~") or not isinstance(reply[1], list):
        raise ValueError("command-info array or subcommand set required")
    result = []
    for entry in reply[1]:
        if entry[1] in (None, ""):
            result.append(entry)
            continue
        if entry[0] != "*" or len(entry[1]) != 10:
            raise ValueError("command-info entry must have ten fields")
        fields = list(entry[1])
        for position in (2, 6, 7):
            fields[position] = [fields[position][0], sorted(fields[position][1], key=repr)]
        fields[8] = [fields[8][0], [mapping(row) for row in fields[8][1]]]
        fields[9] = command_info(fields[9])
        result.append(["*", fields])
    return [reply[0], sorted(result, key=repr) if reply[0] == "~" else result]


def _prose(node):
    """Keep the string type and require nonempty, printable UTF-8."""
    kind, value = node
    if kind == "$":
        value = bytes.fromhex(value).decode()
    if kind not in ("+", "$") or not value.strip() or not value.isprintable():
        raise ValueError("invalid documentation text")
    return [kind, "<description>"]


def help_shape(request, reply):
    """Compare HELP syntax literally, leaving the raw replies in the report."""
    if len(request) < 2 or str(request[1]).upper() != "HELP" or reply[0] not in ("*", "%"):
        return reply
    family = str(request[0]).upper()
    kind, rows = reply
    if family in ("FT.CONFIG", "_FT.CONFIG"):
        if kind == "%":
            return [kind, [[key, [value[0], [[k, _prose(v) if k == ["+", "Description"] else v]
                                            for k, v in value[1]]]] for key, value in rows]]
        return [kind, [[tag, [name, desc, _prose(text), label, value]]
                       for tag, (name, desc, text, label, value) in rows]]
    if family not in ("ACL", "CLIENT", "COMMAND", "CONFIG", "HOTKEYS", "LATENCY",
                      "MEMORY", "MODULE", "OBJECT", "PUBSUB", "SLOWLOG", "XGROUP",
                      "XINFO", "SENTINEL", "JSON.DEBUG") or kind != "*":
        return reply
    lines = []
    for index, node in enumerate(rows):
        tag, value = node
        text = bytes.fromhex(value).decode() if tag == "$" else value
        if family == "JSON.DEBUG":
            prefix, sep, description = text.partition(" - ")
        elif index == 0:
            prefix, sep, description = text.partition(". ")
        elif text.startswith("    ") and not text.lstrip().startswith(("* ", "[")):
            prefix, sep, description = text[:len(text)-len(text.lstrip())], "", text.lstrip()
        elif text.strip().startswith(("* LIB-NAME", "* LIB-VER")):
            prefix, sep, description = text.partition(": ")
        else:
            lines.append(node)
            continue
        _prose(["+", description])
        lines.append([tag, prefix + sep])
    return [kind, lines]


def command_docs(reply):
    """Only documented maps/flag sets are unordered; syntax arrays stay ordered."""
    def mapping(node, normalize):
        if node[0] == "%":
            pairs = node[1]
        elif node[0] == "*" and len(node[1]) % 2 == 0:
            pairs = zip(node[1][::2], node[1][1::2])
        else:
            raise ValueError("command documentation map required")
        # Keep a list, not a dict: repeated requested commands must retain the
        # same multiplicity in the wire response.
        return [node[0], sorted([[key, normalize(key, value)] for key, value in pairs], key=repr)]

    def document(node):
        def field(key, value):
            name = bytes.fromhex(key[1]) if key[0] == "$" else key[1]
            if name in (b"summary", b"complexity", b"replaced_by"):
                return _prose(value)
            if name == b"history":
                return [value[0], [[tag, [version, _prose(text)]]
                                   for tag, (version, text) in value[1]]]
            if name == b"arguments":
                if value[0] != "*" or not isinstance(value[1], list):
                    raise ValueError("ordered command argument array required")
                return [value[0], [document(argument) for argument in value[1]]]
            if name == b"subcommands":
                return command_docs(value)
            if name in (b"flags", b"doc_flags"):
                if value[0] not in ("*", "~"):
                    raise ValueError("documentation flags collection required")
                return [value[0], sorted(value[1], key=repr)]
            return value
        return mapping(node, field)

    return mapping(reply, lambda _key, value: document(value))


def compare(label, expected, actual, bounds):
    if label not in ("server clock bounds", "server INFO schema", "server diagnostic numeric schema",
                     "server latency histogram contract", "command key specification maps",
                     "command documentation maps", "module registry metadata"):
        return None
    try:
        if label == "module registry metadata":
            return (module_inventory(expected) == module_inventory(actual),
                    "module names, versions, arguments and RESP types; registration order and backend paths retained separately")
        if label == "command key specification maps":
            return command_info(expected) == command_info(actual), "command fields exact; key-spec maps and flag sets unordered"
        if label == "command documentation maps":
            return command_docs(expected) == command_docs(actual), "documentation schema, ordered arguments and history versions, independent prose"
        if label == "server clock bounds":
            for reply, (started, finished) in zip((expected, actual), bounds, strict=True):
                if reply[0] != "*" or len(reply[1]) != 2 or any(value[0] != "$" for value in reply[1]):
                    return False, "two bulk integers: Unix seconds and microseconds"
                seconds, micros = [int(bytes.fromhex(value[1])) for value in reply[1]]
                clock = seconds * 1_000_000_000 + micros * 1000
                if not 0 <= micros < 1_000_000 or not started <= clock + 1000 <= finished + 1000:
                    return False, "returned wall clock lies within its own request interval"
            return True, "returned wall clock lies within its own request interval"
        if label == "server INFO schema":
            left, right = info_fields(expected), info_fields(actual)
            if expected[0] != actual[0]:
                return False, "RESP2 bulk / RESP3 verbatim type"
            for key in (b"redis_mode", b"cluster_enabled", b"role"):
                if key in left and (key not in right or left[key] != right[key]):
                    return False, "mismatched server mode or role"
            missing = sorted(key.decode() for key in left if key not in right)
            return True, ("INFO framing and mode; backend diagnostic field gaps retained, not semantic equivalence: "
                          + ", ".join(missing))
        if label == "server latency histogram contract":
            return (expected[0] == actual[0] and histogram_contract(expected) == histogram_contract(actual),
                    "command names and valid cumulative histogram; timings and call totals not equated")
        if expected[0] != actual[0]:
            return False, "diagnostic RESP aggregate type"
        for reply in (expected, actual):
            for value in reply_map(reply).values():
                numeric_schema(value)
        return True, "numeric diagnostic value validity only; allocator fields and accounting not equated"
    except (ValueError, TypeError, IndexError, OverflowError) as error:
        return False, str(error)
