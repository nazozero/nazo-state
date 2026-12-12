"""KNN candidate selection is separate from final Search ordering and scoring."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory

from persistence import plain, redis_server
from matrix import settle_reference_index
from streams import server
from wire import Connection


def run(args, output):
    def scenario(kind, directory):
        directory.mkdir()
        instance = redis_server(args,directory) if kind=='redis' else server(args.nazo_server,directory)
        rows=[]
        with instance as port, closing(Connection(port)) as c:
            assert c.request('FT.CREATE','i','SCORE_FIELD','s','SCHEMA','t','TEXT','v','VECTOR','FLAT',6,
                             'TYPE','FLOAT32','DIM',2,'DISTANCE_METRIC','L2') == ['+','OK']
            for name,x,text,score in [('far',9.,'needle needle',0.4),('near',0.,'needle',0.1),
                                      ('middle',2.,'needle needle needle',0.9),('tie',-2.,'needle',0.8)]:
                command=('HSET',name,'v',struct.pack('<2f',x,0.),'t',text,'s',score)
                reply=c.request(*command);settle_reference_index(c,command,reply)
            for dialect in (1,2,3,4):
              for expr in ('*','@t:needle'):
                for scorer in ((),('SCORER','TFIDF'),('SCORER','DOCSCORE')):
                  for withscores in ((),('WITHSCORES',)):
                    for count in (3,4):
                        command=('FT.SEARCH','i',f'{expr}=>[KNN {count} @v $q AS d]','PARAMS',2,'q',struct.pack('<2f',0,0),
                                 'RETURN',2,'t','d',*scorer,*withscores,'DIALECT',dialect)
                        rows.append((command,c.request(*command)))
            for direction in ('ASC','DESC'):
                command=('FT.SEARCH','i','*=>[KNN 4 @v $q AS d]','PARAMS',2,'q',struct.pack('<2f',0,0),
                         'SORTBY','d',direction,'RETURN',1,'d','DIALECT',2)
                rows.append((command,c.request(*command)))
        return rows
    with TemporaryDirectory() as temporary:
        root=Path(temporary)
        expected=scenario('redis',root/'redis')
        actual=scenario('nazo',root/'nazo') if args.nazo_server else expected
        differences=0
        for (command,e),(acmd,a) in zip(expected,actual,strict=True):
            assert command==acmd
            equal=e==a;differences+=not equal
            output.write(json.dumps(dict(command=[v.hex()if isinstance(v,bytes)else v for v in command],
                                         expected=e,actual=a,expected_plain=plain(e),equal=equal))+'\n')
    return dict(checks=len(expected),differences=differences)


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--redis-server',type=Path,required=True)
    parser.add_argument('--modules',type=Path,required=True)
    parser.add_argument('--nazo-server',type=Path)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args()
    with args.output.open('w')as output:result=run(args,output)
    print(json.dumps(result,sort_keys=True))
    if result['differences']:raise SystemExit(1)
