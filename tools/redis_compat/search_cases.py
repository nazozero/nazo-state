"""Query Engine documents, indexes and KNN over binary HASH and JSON coordinates."""
import struct


def cases(proto):
    origin = struct.pack("<ff", 1, 0)
    north = struct.pack("<ff", 0, 1)
    for kind in ("HASH", "JSON"):
        for algorithm, metric in (("FLAT", "L2"), ("HNSW", "COSINE"), ("HNSW", "IP"), ("SVS-VAMANA", "L2")):
            label = f"search {kind} {algorithm} {metric}"
            prefix = f"p{proto}/ft/{kind}/{algorithm}/{metric}/"
            index = prefix + "idx"
            a, b = prefix + "a", prefix + "b"
            fields = []
            for name, field_type in (("v", "VECTOR"), ("t", "TEXT"), ("color", "TAG"), ("n", "NUMERIC")):
                fields += (["$." + name, "AS", name] if kind == "JSON" else [name]) + [field_type]
                if name == "v":
                    fields += [algorithm, 6, "DIM", 2, "TYPE", "FLOAT32", "DISTANCE_METRIC", metric]
            create = ["FT.CREATE", index, "ON", kind, "PREFIX", 1, prefix, "SCHEMA", *fields]
            def change(key, v, color, n):
                if kind == "HASH":
                    return ["HSET", key, "v", v, "t", "car " + color, "color", color, "n", n]
                coords = "[1,0]" if v == origin else "[0,1]"
                return ["JSON.SET", key, "$", f'{{"v":{coords},"t":"car {color}","color":"{color}","n":{n}}}']
            def knn(expr, extra):
                return ["FT.SEARCH", index, f"{expr}=>[KNN 2 @v $blob AS d]", "PARAMS", 2, "blob", origin, "SORTBY", "d", *extra, "DIALECT", 2]
            reqs = [
                change(a, origin, "red", 7), create, create,
                ["FT.ALIASADD",index+"alias",index],["FT.ALIASADD",index+"alias",index],
                ["FT.ALIASUPDATE",index+"alias",index],["FT.TAGVALS",index+"alias","color"],
                knn("*", ["RETURN", 1, "d"]), change(b, north, "blue", 10),
                knn("*", ["RETURN", 2, "d", "color"]),
                ["FT.SEARCH",index,"@v:[VECTOR_RANGE 0.1 $blob]","PARAMS",2,"blob",origin,"NOCONTENT","DIALECT",2],
                ["FT.SEARCH",index,"@v:[VECTOR_RANGE $r $blob]=>{$YIELD_DISTANCE_AS: dist}","PARAMS",4,"blob",origin,"r","3","SORTBY","dist","RETURN",1,"dist","DIALECT",2],
                ["FT.SEARCH",index,"*=>[KNN 1 @v $blob AS d]","PARAMS",2,"blob",b"bad","DIALECT",2],
                knn("(@color:{blue})", ["RETURN", 1, "d"]),
                knn("(@color:{blue} @n:[(7 11])",["NOCONTENT"]),
                knn("((@color:{blue}|@color:{red}) -@n:[(7 +inf])",["NOCONTENT"]),
                ["FT.SEARCH",index,"ca* @color:{red|blue}","SORTBY","n","ASC","RETURN",1,"color"], knn("(@n:[8 11])", ["NOCONTENT"]),
                ["FT.SEARCH", index, "@t:red", "RETURN", 1, "t"],
                ["FT.SEARCH", index, "car", "SORTBY", "n", "ASC", "RETURN", 3, "color", "AS", "c", "LIMIT", 1, 1],
                change(a, origin, "green", 11), knn("(@color:{red})", ["NOCONTENT"]),
                ["DEL", a], knn("*", ["RETURN", 1, "d"]), ["PEXPIRE", b, 0], knn("*", ["NOCONTENT"]),
                ["FT.ALTER",index,"SCHEMA","ADD","extra","TEXT"], ["FT.ALTER",index,"SCHEMA","ADD","extra","TEXT"],
                ["FT.ALIASDEL",index+"alias"],["FT.ALIASDEL",index+"alias"],["FT.ALIASADD",index+"alias",index],
                ["FT._LIST"], ["FT.DROPINDEX", index+"alias"], ["FT.DROPINDEX", index],
            ]
            for request in reqs:
                yield label, request
    prefix=f"p{proto}/ft/language/"
    index=prefix+"i"
    dictionary=prefix+"dictionary"
    for request in [
        ["FT.CREATE",index,"PREFIX",1,prefix,"SCHEMA","t","TEXT","p","NUMERIC","color","TAG"],
        ["HSET",prefix+"a","t","car cart","p",2,"color","red"],
        ["HSET",prefix+"b","t","car apple","p",3,"color","blue"],
        ["FT.DICTDUMP",dictionary],["FT.DICTADD",dictionary,"cart","car","cart"],
        ["FT.DICTDEL",dictionary,"cart","cart"],["FT.DICTDUMP",dictionary],
        ["FT.SPELLCHECK",index,"cqr apple"],["FT.SPELLCHECK",index,"car"],
        ["FT.SPELLCHECK",index,"cqr","FULLSCOREINFO"],
        ["FT.SPELLCHECK",index,"cqr","TERMS","EXCLUDE",dictionary],
        ["FT.SPELLCHECK",index,"ca","DISTANCE",2],
        ["FT.AGGREGATE",index,"*","LOAD",2,"@color","@p","SORTBY",2,"@p","ASC"],
        ["FT.AGGREGATE",index,"*","GROUPBY",1,"@color","REDUCE","COUNT",0,"AS","n","SORTBY",2,"@color","ASC"],
        ["FT.AGGREGATE",index,"*","GROUPBY",0,"REDUCE","SUM",1,"@p","AS","s","REDUCE","AVG",1,"@p","AS","m"],
        ["FT.AGGREGATE",index,"*","LOAD",1,"@p","SORTBY",2,"@p","ASC","LIMIT",0,1],
        ["FT.SYNUPDATE",index,"group","auto","car"],
        ["FT.SYNUPDATE",index,"group","van","vehicle"],
        ["FT.SYNUPDATE",index,"other","auto","van"],
        ["FT.SEARCH",index,"auto","RETURN",1,"p","SORTBY","p"],
        ["FT.SEARCH",index,"vehicle","RETURN",1,"p","SORTBY","p"],
        ["FT.DROPINDEX",index],
    ]:
        yield "search aggregation and language",request
