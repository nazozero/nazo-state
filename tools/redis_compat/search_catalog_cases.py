"""Atomic document deletion, conditional callbacks and explicit schema rescans."""


def cases(protocol):
    label = "search catalog mutation and scan contract"
    for request in (
        ["SELECT", 0], ["FLUSHALL"], ["HSET", "doc", "a", "red"],
        ["FT.CREATE", "i", "SCHEMA", "a", "TEXT"],
        ["FT.CREATE", "j", "SCHEMA", "a", "TEXT"],
        ["FT.SYNUPDATE", "i", "g", "SKIPINITIALSCAN", "red", "blue"],
        ["FT.ALIASADD", "alias", "i"],
        ["FT.SEARCH", "i", "blue", "NOCONTENT"],
        ["FT.SYNUPDATE", "i", "g", "red", "blue"],
        ["FT.SEARCH", "i", "blue", "NOCONTENT"],
    ):
        yield label, request
    for command, options in (("FT.DROPINDEX", []), ("FT.DROPINDEX", ["DD"]),
                             ("FT.DROP", []), ("FT.DROP", ["KEEPDOCS"])):
        for request in (
            ["SELECT", 0], ["FLUSHALL"],
            ["FT.CREATE", "i", "PREFIX", 1, "d:", "SCHEMA", "a", "TEXT"],
            ["HSET", "d:a", "a", "zero"], ["HSET", "d:b", "a", "zeroonly"],
            ["SELECT", 1], ["HSET", "d:a", "a", "one"],
            ["HSET", "d:c", "a", "oneonly"], [command, "i", *options],
            ["EXISTS", "d:a", "d:b", "d:c"], ["SELECT", 0],
            ["EXISTS", "d:a", "d:b", "d:c"], ["FT._LIST"],
        ):
            yield label, request
    for destination in ("outside", "d:new"):
        for replacement in ("absent", "string", "hash"):
            for request in (
                ["SELECT", 0], ["FLUSHALL"],
                ["FT.CREATE", "i", "PREFIX", 1, "d:", "SCHEMA", "a", "TEXT"],
                ["FT.CREATE", "other", "PREFIX", 1, "d:", "SCHEMA", "a", "TEXT"],
                ["HSET", "d:base", "a", "base"], ["SELECT", 1],
                ["HSET", "d:old", "a", "old"], ["RENAME", "d:old", destination],
            ):
                yield label, request
            if replacement == "string":
                yield label, ["SET", "d:old", "string"]
            elif replacement == "hash":
                yield label, ["HSET", "d:old", "a", "fresh"]
            for request in (
                ["FT.SEARCH", "i", "*", "NOCONTENT"], ["WATCH", "d:old"],
                ["FT.DROPINDEX", "i", "DD"], ["MULTI"], ["PING"], ["EXEC"],
                ["EXISTS", "d:base", "d:old", destination],
                ["FT.SEARCH", "other", "*", "NOCONTENT"],
                ["SELECT", 0], ["EXISTS", "d:base"],
            ):
                yield label, request
    for request in (
        ["SELECT", 0], ["FLUSHALL"],
        ["FT._CREATEIFNX", "i", "SCHEMA", "a", "TEXT"],
        ["FT._CREATEIFNX", "i", "SCHEMA", "bad", "BOGUS"],
        ["FT._CREATEIFNX", "i"],
        ["FT.CREATE", "j", "SCHEMA", "a", "TEXT"],
        ["FT._ALIASADDIFNX", "alias", "i"], ["FT._ALIASADDIFNX", "alias", "i"],
        ["FT._ALIASADDIFNX", "alias", "j"],
        ["FT._ALIASADDIFNX", "alias", "missing"],
        ["FT._ALIASDELIFX", "missing"], ["FT._ALIASDELIFX", "i"],
        ["FT._ALIASDELIFX", "alias"], ["FT.ALIASLIST", "i"],
        ["FT._ALTERIFNX", "i", "SCHEMA", "ADD", "a", "BOGUS", "b", "TAG"],
        ["FT.ALTER", "i", "SCHEMA", "ADD", "b", "TAG"],
        ["FT._ALTERIFNX", "i", "SCHEMA", "ADD", "b", "NUMERIC"],
        ["FT._DROPINDEXIFX", "missing"], ["FT._DROPIFX", "missing"],
        ["FT._DROPINDEXIFX", "missing", "WHAT"], ["FT._DROPIFX", "missing", "WHAT"],
        ["FT.DROPINDEX", "missing", "WHAT"], ["FT.DROP", "missing", "WHAT"],
        ["FT.DROPINDEX", "i", "WHAT"], ["FT.DROP", "i", "WHAT"],
        ["FT._DROPINDEXIFX", "i", "WHAT"],
        ["FT.DROPINDEX", "i", "DD", "DD"], ["FT.DROP", "i", "KEEPDOCS", "KEEPDOCS"],
        ["FT.DROP"], ["FT._DROPIFX"],
        ["SELECT", 1], ["FT._CREATEIFNX", "i", "SCHEMA", "a", "TEXT"],
        ["FT._CREATEIFNX", "new", "SCHEMA", "a", "TEXT"], ["SELECT", 0],
        ["HSET", "d", "a", "red", "n", 4, "tag", "x"],
        ["FT.SYNUPDATE", "i", "g", "SKIPINITIALSCAN", "red", "blue"],
        ["FT.SEARCH", "i", "blue", "NOCONTENT"],
        ["FT.SYNUPDATE", "i", "g", "red", "blue"],
        ["FT.SEARCH", "i", "blue", "NOCONTENT"],
        ["FT.SYNUPDATE", "i", "empty", "SKIPINITIALSCAN"],
        ["FT.ALTER", "i", "SKIPINITIALSCAN", "SCHEMA", "ADD", "tag", "TAG"],
        ["FT.SEARCH", "i", "@tag:{x}", "NOCONTENT"],
        ["HSET", "d", "unindexed", "change"],
        ["FT.SEARCH", "i", "@tag:{x}", "NOCONTENT"],
        ["HSET", "d", "tag", "x"],
        ["FT.SEARCH", "i", "@tag:{x}", "NOCONTENT"],
    ):
        yield label, request
    for scope in ("exec", "lua"):
        for request in (
            ["SELECT", 0], ["FLUSHALL"],
            ["FT.CREATE", "i", "PREFIX", 1, "d:", "SCHEMA", "a", "TEXT"],
            ["FT.CREATE", "other", "PREFIX", 1, "d:", "SCHEMA", "a", "TEXT"],
            ["HSET", "d:source", "a", "red"], ["SET", "outside", "kept"],
        ):
            yield label, request
        if scope == "exec":
            for request in (["MULTI"], ["FT.DROPINDEX", "i", "DD"],
                            ["FT.SEARCH", "other", "*", "NOCONTENT"], ["EXEC"]):
                yield label, request
        else:
            yield label, ["EVAL", "redis.call('FT.DROPINDEX','i','DD'); return redis.call('FT.SEARCH','other','*','NOCONTENT')", 0]
        for request in (["EXISTS", "d:source"], ["GET", "outside"],
                        ["FT.SEARCH", "other", "*", "NOCONTENT"], ["FT._LIST"]):
            yield label, request
