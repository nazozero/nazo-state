"""Stateful module cases run on the distribution profile with explicit labels and timestamps."""
def cases(version):
    prefix = f"ts{version}/"
    def k(s):
        return prefix + s
    topic = f"sensor{version}"
    primary, second, missing, wrong = map(k, ("a", "z", "absent", "string"))
    for command in [
        ["TS.CREATE", primary, "RETENTION", 1024, "CHUNK_SIZE", 128, "DUPLICATE_POLICY", "LAST", "LABELS", topic, "active", "region", "south", "name", "one"],
        ["TS.CREATE", second, "ENCODING", "UNCOMPRESSED", "LABELS", topic, "active", "region", "south"],
        ["TYPE", primary], ["TYPE", second], ["TS.GET", primary],
        ["TS.CREATE", primary], ["SET", wrong, "text"],
        ["TS.GET", wrong], ["TS.ADD", wrong, 1, 2], ["TS.RANGE", missing, "-", "+"],
        ["TS.ADD", primary, 2, 3.5], ["TS.ADD", primary, 16, 2.5], ["TS.ADD", primary, 5, -1],
        ["TS.ADD", primary, 2, 4, "ON_DUPLICATE", "FIRST"], ["TS.GET", primary],
        ["TS.MADD", primary, 17, -4, missing, 2, 3, second, 17, 9, wrong, 1, 3, primary, 33, 10],
        ["TS.INCRBY", primary, 1, "TIMESTAMP", 33], ["TS.DECRBY", primary, 2, "TIMESTAMP", 34],
        ["TS.INCRBY", primary, 3, "TIMESTAMP", 30], ["TS.ADD", second, 17, 3],
        ["TS.GET", primary, "LATEST"], ["TS.RANGE", primary, "-", "+"],
        ["TS.REVRANGE", primary, "-", "+", "COUNT", 3], ["TS.RANGE", primary, 2, 33, "FILTER_BY_TS", 2, 5, 34],
        ["TS.RANGE", primary, "-", "+", "FILTER_BY_VALUE", -1, 10],
        *[["TS.RANGE", primary, "-", "+", "AGGREGATION", agg, 8, "EMPTY"] for agg in
            ("avg", "sum", "min", "max", "range", "count", "first", "last", "std.p", "std.s", "var.p", "var.s")],
        ["TS.RANGE", primary, 1, 40, "ALIGN", "-", "AGGREGATION", "sum", 8, "BUCKETTIMESTAMP", "~"],
        ["TS.ADD", primary, 100, 11.5], ["TS.ALTER", primary, "RETENTION", 70],
        ["TS.ADD", primary, 29, -2], ["TS.RANGE", primary, "-", "+"],
        ["TS.QUERYINDEX", topic + "=active"], ["TS.QUERYINDEX", topic + "=active", "name!="],
        ["TS.QUERYINDEX", topic + "=active", "region!=(north,east)"], ["TS.QUERYINDEX", topic + "!="],
        ["TS.MGET", "WITHLABELS", "FILTER", topic + "=active"], ["TS.MGET", "SELECTED_LABELS", "region", "name", "FILTER", topic+"=active"],
        ["TS.MRANGE", "-", "+", "AGGREGATION", "max", 8, "WITHLABELS", "FILTER", topic + "=active"],
        ["TS.MRANGE", "-", "+", "AGGREGATION", "min,max,avg", 8, "WITHLABELS", "FILTER", topic + "=active"],
        ["TS.MREVRANGE", "-", "+", "COUNT", 2, "AGGREGATION", "countnan,countall,avg", 8, "EMPTY", "FILTER", topic + "=active"],
        ["TS.MRANGE", "-", "+", "AGGREGATION", "min,max", 8, "FILTER", topic + "=active", "GROUPBY", "region", "REDUCE", "sum"],
        ["TS.MRANGE", "-", "+", "AGGREGATION", "min,max", 8, "FILTER", topic + "=active", "GROUPBY", "region", "REDUCE", "min,max"],
        ["TS.MREVRANGE", "-", "+", "FILTER", topic + "=active"],
        ["TS.MRANGE", "-", "+", "WITHLABELS", "FILTER", topic + "=active", "GROUPBY", "region", "REDUCE", "sum"],
        ["TS.ALTER", primary, "LABELS", topic, "gone"], ["TS.QUERYINDEX", topic + "=active"],
        ["TS.DEL", primary, 33, 33], ["TS.DEL", primary, 30, 29], ["TS.GET", primary],
        ["TS.DEL", primary, "-", "+"], ["TYPE", primary], ["TS.GET", primary], ["TS.ALTER", missing],
        ["MULTI"], ["TS.ADD", primary, 1, 9], ["TS.MADD", primary, 2, 3, second, 20, 8],
        ["TS.RANGE", primary, "-", "+"], ["EXEC"],
    ]:
        yield "time series samples, labels, retention and aggregation", command
    for mode in ("BLOCK", "FIRST", "LAST", "MIN", "MAX", "SUM"):
        name = k(mode)
        for command in [["TS.CREATE",name,"DUPLICATE_POLICY",mode],["TS.ADD",name,1,5],
                    ["TS.ADD",name,1,4],["TS.GET",name],["TS.ADD",name,1,"NaN"],
                    ["TS.GET",name],["TS.ADD",name,2,"nan"],["TS.ADD",name,2,7],["TS.GET",name]]:
            yield "time series duplicate policies and NaNs", command

    for timestamp, value in enumerate(("0", "-0", "0.3", "-0.75", "0.01", "1000000.5", "1e-6", "1e20", "1e-20", "12345678901234568", "0.30000000000000004", "NaN")):
        key = k("number")
        yield "time series number rendering", ["TS.ADD", key, timestamp, value]
        yield "time series number rendering", ["TS.GET", key]


    name=k("weighted")
    for ts,val in ((2,2),(5,5),(16,16),(17,17),(33,33),(34,34),(70,7),(72,7)):
        yield "time-weighted series", ["TS.ADD", name, ts, val]
    for lo, hi in [(0,100),(3,50),(11,43),(20,32),(14,34),(34,34)]:
        for agg in ("twa","last","avg","countnan","countall"):
            for opts in ([],["EMPTY"]):
                yield "weighted, clipped and empty buckets", ["TS.RANGE",name,lo,hi,"AGGREGATION",agg,8,*opts]
    for t,val in [(1,"nan"),(2,"nan"),(10,3),(11,"nan"),(20,5),(32,"nan"),(65,8)]:
        yield "NaN timestamps", ["TS.ADD", k("nans"), t, val]
    for agg in ("avg","last","sum","count","countAll","countNaN"):
        for opts in ([],["EMPTY"]):
            yield "NaN bucket presence", ["TS.RANGE",k("nans"),"-","+","AGGREGATION",agg,8,*opts]

    source, dest, dest2, spare = map(k, ("compact","daily","peak","spare"))
    for cmd in [
        ["TS.CREATERULE",source,dest,"AGGREGATION","avg",0],["TS.CREATERULE",source,dest,"AGGREGATION","avg",5],
        ["TS.CREATE",source,"DUPLICATE_POLICY","LAST"],["TS.CREATE",dest,"LABELS",topic,"rule"],["TS.CREATE",dest2],
        ["TS.CREATE",spare],["TS.ADD",source,0,1],["TS.ADD",source,1,3],["TS.DELETERULE",source,dest],
        ["TS.CREATERULE",source,dest,"AGGREGATION","avg",4,1],["TS.CREATERULE",source,dest2,"AGGREGATION","MAX",8],
        ["TS.CREATERULE",spare,dest,"AGGREGATION","min",4],["TS.CREATERULE",dest,spare,"AGGREGATION","min",4],
        ["TS.ADD",source,3,5],["TS.GET",dest],["TS.GET",dest,"LATEST"],
        ["TS.ADD",source,7,7],["TS.RANGE",dest,"-","+"],["TS.RANGE",dest,"-","+","LATEST"],
        ["TS.ADD",source,6,20],["TS.GET",dest,"LATEST"],["TS.GET",dest2,"LATEST"],
        ["TS.MADD",source,8,8,source,9,10,spare,1,2],["TS.REVRANGE",dest,"-","+","LATEST"],
        ["TS.ADD",source,7,9],["TS.DEL",source,3,3],["TS.RANGE",dest,"-","+","LATEST"],
        ["TS.MGET","LATEST","WITHLABELS","FILTER",topic+"=rule"],
        ["TS.MRANGE","-","+","LATEST","FILTER",topic+"=rule"],
        ["MULTI"],["TS.ADD",source,11,12],["TS.ADD",source,12,16],["TS.MADD",source,15,19,source,16,8],["EXEC"],
        ["TS.RANGE",dest,"-","+"],["TS.GET",dest,"LATEST"],["TS.GET",dest2,"LATEST"],
        ["TS.DELETERULE",source,dest2],["TS.ADD",source,24,1],["TS.GET",dest2,"LATEST"],
        ["TS.CREATERULE",source,spare,"AGGREGATION","min",4],["TS.DELETERULE",source,spare]
    ]:
        yield "time series rule creation, bucket finalization, backfill and delete",cmd

    parent,child,other=map(k,("detach","child","newsrc"))
    for cmd in [
        ["TS.CREATE",parent],["TS.CREATE",child,"LABELS",topic,"detach"],["TS.CREATE",other],
        ["TS.CREATERULE",parent,child,"AGGREGATION","sum",3],["TS.ADD",parent,1,2],
        ["TS.GET",child,"LATEST"],["DEL",parent],["TS.GET",child,"LATEST"],
        ["TS.MGET","LATEST","FILTER",topic+"=detach"],["TS.MRANGE","-","+","LATEST","FILTER",topic+"=detach"],
        ["TS.CREATERULE",other,child,"AGGREGATION","min",2],["TS.ADD",other,3,8],
        ["PEXPIRE",child,0],["TS.DELETERULE",other,child],["TS.CREATE",child],
        ["TS.CREATERULE",other,child,"AGGREGATION","sum",5],["TS.ADD",other,4,7],["TS.GET",child,"LATEST"],
    ]:
        yield "time series expired or independently deleted endpoints",cmd

    for mode in ("avg","min","max","range","sum","last","first","std.p","std.s","var.p","var.s","twa"):
        s,d=k("rule"+mode),k("out"+mode)
        for cmd in [["TS.CREATE",s,"DUPLICATE_POLICY","LAST"],["TS.CREATE",d],["TS.CREATERULE",s,d,"AGGREGATION",mode,4]]:
            yield "rule aggregation",cmd
        for t,v in ((1,1),(2,3),(5,5),(7,7),(9,9),(6,4),(5,10)):
            yield "rule sample",["TS.ADD",s,t,v]
            yield "rule output",["TS.RANGE",d,"-","+","LATEST"]

    x,y=k("pivot-a"),k("pivot-b")
    for cmd in [
        ["TS.CREATE",x,"LABELS",topic,"pivot","a","1","b","2"],["TS.CREATE",y,"LABELS",topic,"pivot","a","2"],
        ["TS.ADD",x,1,2],["TS.ADD",y,2,3],["TS.ADD",x,2,5],
        ["TS.ADD",x,9,1],["TS.ADD",y,11,6],
        ["TS.QUERYLABELS","LABELS","FILTER",topic+"=pivot"],["TS.QUERYLABELS","VALUES","a","FILTER",topic+"=pivot"],
        ["TS.QUERYLABELS","X"],["TS.QUERYLABELS","VALUES","a","FILTER"],
        ["TS.NRANGE",2,x,y,"-","+"],["TS.NREVRANGE",2,x,y,2,11,"COUNT",2],
        ["TS.NRANGE",2,x,y,"-","+","AGGREGATION","sum,avg","last",4],
        ["TS.NRANGE",1,x,"-","+","AGGREGATION","max,min,count",4,"EMPTY"],
        ["TS.NRANGE",2,x,y,"-","+","AGGREGATION","sum",4],
        ["TS.NRANGE",2,x,k("missing"),"-","+"],
        ["TS.NRANGE",0,x,"-","+"],
        ["TS.RANGE",x,"-","+","AGGREGATION","sum,avg",4,"EMPTY"],
        ["TS.REVRANGE",y,"-","+","AGGREGATION","last,countall",4,"COUNT",1],
        ["TS.READ",x,"+"],["TS.READ",x,"$", "BLOCK",5,3],["TS.READ",k("absent"),"-"],
        ["TS.READ",x,"-","BLOCK",5,100,"MAX_COUNT",1],["TS.READ",x,"-","MAX_COUNT",1],
        ["TS.READ",x,4,"BLOCK",1,20],
        ["MULTI"],["TS.READ",x,"$","BLOCK",0,1],["TS.NRANGE",2,x,y,"-","+"],["EXEC"],
    ]:
        yield "time series pivot, label vocabulary and inclusive cursor reads",cmd
