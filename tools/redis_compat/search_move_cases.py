"""MOVE has deletion notifications, with no destination Search reindex."""

def ordinary_cases():
 for source,destination,probe in [(0,1,False),(1,0,False),(1,2,False),(1,2,True),(2,1,False),(2,1,True),(0,2,False),(2,0,False)]:
  label=f"search MOVE {source}->{destination}/db0={probe}"
  yield label,["SELECT",0]
  yield label,["FLUSHALL"]
  yield label,["FT.CREATE","i","PREFIX",1,"d:","SCHEMA","t","TEXT"]
  yield label,["HSET","d:anchor","t","anchor"]
  if probe:yield label,["HSET","d:k","t","base"]
  yield label,["SELECT",source]
  yield label,["HSET","d:k","t","source"]
  yield label,["FT.SEARCH","i","*","NOCONTENT","SCORER","DOCSCORE"]
  yield label,["MOVE","d:k",destination]
  for db in (0,source,destination):
   yield label,["SELECT",db]
   for query in ("*","source","base"):
    yield label,["FT.SEARCH","i",query,"NOCONTENT","SCORER","DOCSCORE"]
   yield label,["FT.GET","i","d:k"]
  yield label,["SELECT",destination]
  yield label,["HSET","d:k","u","1"]
  yield label,["FT.SEARCH","i","*","NOCONTENT","SCORER","DOCSCORE"]
  yield label,["HSET","d:k","t","new"]
  yield label,["FT.SEARCH","i","*","NOCONTENT","SCORER","DOCSCORE"]
  yield label,["DEL","d:k"]
  yield label,["FT.SEARCH","i","*","NOCONTENT","SCORER","DOCSCORE"]


def cases(protocol):
    for scope in ("ordinary", "exec", "lua"):
        for label, request in ordinary_cases():
            label = f"{label}/{scope}"
            if scope == "ordinary" or request[0] != "MOVE":
                yield label, request
            elif scope == "exec":
                yield label, ["MULTI"]
                yield label, request
                yield label, ["FT.SEARCH", "i", "*", "NOCONTENT", "SCORER", "DOCSCORE"]
                yield label, ["EXEC"]
            else:
                yield label, [
                    "EVAL",
                    "local n=redis.call('MOVE',KEYS[1],ARGV[1]); "
                    "return {n,redis.call('FT.SEARCH','i','*','NOCONTENT','SCORER','DOCSCORE')}",
                    1, request[1], request[2],
                ]
