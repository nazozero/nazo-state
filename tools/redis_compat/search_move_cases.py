"""MOVE has deletion notifications, with no destination Search reindex."""

def cases(protocol):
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
