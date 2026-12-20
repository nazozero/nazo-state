"""Global logical-key counts and read-only key memory introspection across EXEC."""
from compat_support import compare_modes
from contextlib import closing
from matrix import reference
from streams import server
from wire import Connection


def field(reply,name):
    values=reply[1]
    pairs=values if reply[0]=='%' else zip(values[::2],values[1::2], strict=True)
    return {bytes.fromhex(k[1]).decode(): v for k,v in pairs}[name]


def exercise(port,version):
    rows=[]
    with closing(Connection(port,version)) as c:
        def count(label):
            reply=c.request('MEMORY','STATS');rows.append((label,field(reply,'keys.count')))
        count('initial')
        c.request('SET','memory-key','v');c.request('SELECT',1);c.request('SET','other-db','v')
        count('global from db1');c.request('SELECT',0);count('global from db0')
        c.request('MULTI');c.request('SET','exec-private','v');c.request('MEMORY','STATS');c.request('DEL','memory-key');c.request('MEMORY','STATS');r=c.request('EXEC')
        rows.append(('EXEC before delete',field(r[1][1],'keys.count')));rows.append(('EXEC after delete',field(r[1][3],'keys.count')))
        for key,value in [('short',b'x'),('medium',b'x'*1000),('key:'+'x'*100,b'x'*10000)]:
            c.request('SET',key,value)
            ordinary=c.request('MEMORY','USAGE',key)
            c.request('MULTI');c.request('MEMORY','USAGE',key);transaction=c.request('EXEC')[1][0]
            assert ordinary==transaction,(key,ordinary,transaction)
            assert ordinary[0]==':' and int(ordinary[1])>=len(value)
            rows.append(('unchanged allocation consistent',len(key),len(value),True))
    return rows


def main():
    compare_modes(__doc__, reference, server, exercise)


if __name__=='__main__':main()
