"""LOLWUT version/options/protocol contract. Random artwork and server identity are independent."""
from compat_support import compare_modes
from contextlib import closing
from matrix import reference
from streams import server
from wire import Connection

CASES=[(),('IT',),('VERSION',),('VERSION','no'),('VERSION',-1),('VERSION',0),('VERSION',5,12,2,3),('VERSION',5,0,0,0),('VERSION',5,'bad'),('VERSION',5,10,'bad'),('VERSION',5,10,2,'bad'),('VERSION',6,12,5),('VERSION',6,-1,-1),('VERSION',6,'bad'),('VERSION',6,2,'bad'),('VERSION',7),('VERSION',8),('VERSION',8,'IT'),('VERSION',8,'EN'),('VERSION',8,'unknown','ignored'),('VERSION',4294967302,12,5),('VERSION',9223372036854775808)]

def exercise(port,version):
    result=[]
    with closing(Connection(port,version)) as c:
        for args in CASES:
            response=c.request('LOLWUT',*args)
            if response[0]=='-':result.append((args,response));continue
            assert response[0]==('$' if version==2 else '=')
            raw=bytes.fromhex(response[1])
            if version==3:assert raw.startswith(b'txt:');raw=raw[4:]
            text=raw.decode('utf8');assert text and (' ver. ' in text or ' version ' in text)
            selected=8
            if len(args)>=2 and str(args[0]).lower()=='version':selected=int(args[1])&0xffffffff
            if selected==5:assert any(0x2800<=ord(char)<=0x28ff for char in text)
            elif selected==6:assert '\x1b[' in text
            elif selected==8:assert len(text.splitlines())>=10
            result.append((args,('valid artwork',response[0],selected)))
        c.request('MULTI');c.request('LOLWUT','VERSION',7);response=c.request('EXEC')
        assert response[0]=='*' and len(response[1])==1 and response[1][0][0]==('$' if version==2 else '=')
        result.append(('EXEC','one text reply'))
    return result

def main():
    compare_modes(__doc__, reference, server, exercise)


if __name__=='__main__':main()
