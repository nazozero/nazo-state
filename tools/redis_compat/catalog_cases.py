"""Command discovery, documentation shapes and module/category filtering."""


def cases(_protocol):
    for request in (
        ["COMMAND", "DOCS", "GET", "get", "SELECT", "missing-command"],
        ["COMMAND", "DOCS", "SET", "BITRANGEINTARRAY", "FT.SUGADD", "JSON.GET"],
        ["COMMAND", "DOCS", "COMMAND", "command|docs", "command|help"],
        ["COMMAND", "DOCS", "missing-command", ""],
    ):
        yield "command documentation maps", request
    for request in (
        ["COMMAND", "HELP"], ["COMMAND", "HELP", "extra"], ["COMMAND", "missing"],
        ["COMMAND", "COUNT", "extra"], ["COMMAND", "LIST", "extra"],
        ["COMMAND", "LIST", "FILTERBY", "unknown", "filter"],
    ):
        yield "command introspection admission", request
    yield "command key specification maps", [
        "COMMAND", "INFO", "BITRANGEINTARRAY", "FT.SUGADD", "FT.SUGGET",
        "command|docs", "config|rewrite", "xgroup|help", "xinfo|help",
        "client|reply", "client|pause", "client|unpause",
        "script|help", "function|help", "config|help",
    ]
    for kind, value in (("MODULE", "bf"), ("MODULE", "BF"), ("MODULE", "vectorset"),
                        ("MODULE", "missing-module"), ("ACLCAT", "missing-category"),
                        ("ACLCAT", "@read"), ("PATTERN", "FT.SUG*"),
                        ("PATTERN", "ft.sug*"), ("PATTERN", "c?mmand|*")):
        yield "administration unordered names", ["COMMAND", "LIST", "FILTERBY", kind, value]

    for family in ("SCRIPT", "FUNCTION", "CONFIG", "ACL", "BACKUP", "CLIENT",
                   "HOTKEYS", "LATENCY", "MEMORY", "MODULE", "OBJECT", "PUBSUB",
                   "SLOWLOG", "XGROUP", "XINFO"):
        yield "builtin command help", [family, "HELP"]
        yield "builtin command help", [family, "HELP", "extra"]
        yield "builtin command help", ["MULTI"]
        yield "builtin command help", [family, "HELP"]
        yield "builtin command help", ["EXEC"]
        yield "builtin command help", ["MULTI"]
        yield "builtin command help", [family, "HELP", "extra"]
        yield "builtin command help", ["EXEC"]
