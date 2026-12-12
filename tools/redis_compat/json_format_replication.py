"""Preserve accepted RESP3 JSON mutations across a RESP2 replica link.

Redis 8.12 propagates ARRPOP FORMAT verbatim and its RESP2 replica rejects that
option. Keep this observable reference defect in the raw results. Nazo links
are checked against the primary's accepted mutation, with the resulting
compatibility difference reported explicitly; they must not silently lose a pop.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import tempfile
from matrix import reference
from replication_offsets import eventually, info
from streams import server
from wire import Connection, recording


def flow(first, second, source_redis):
    rows=[]
    with closing(Connection(first,3)) as primary, closing(Connection(second,3)) as replica:
        primary.sock.settimeout(7)
        replica.sock.settimeout(7)
        if source_redis:
            assert primary.request('CONFIG','SET','repl-diskless-sync-delay',0)==['+','OK']
        assert replica.request('REPLICAOF','127.0.0.1',first)==['+','OK']
        assert eventually(lambda:info(replica).get('master_link_status')=='up',8)
        history=info(primary)['master_replid']
        key='json:replicated:formats'
        stages=[
          [('JSON.SET',key,'$','[true,[0.3,0.1],{"x":2}]','FPHA','FP16'),
           ('PEXPIREAT',key,4000000000000),
           ('JSON.ARRPOP',key,'FORMAT','EXPAND','$',1,'ignored')],
          [('JSON.SET',key,'$','[1,2,3]'),('MULTI',),
           ('JSON.ARRPOP',key,'FORMAT','STRINGS','$',0),
           ('JSON.ARRPOP',key,'FORMAT','EXPAND1','$','bad'),('EXEC',)],
          [('JSON.SET',key,'$','[[0.3,0.1],true]','FPHA','FP16'),
           ('EVAL',"redis.setresp(3); return redis.call('JSON.ARRPOP',KEYS[1],'FORMAT','EXPAND1','$',0)",1,key)],
          [('JSON.SET',key,'$','{"v":2}'),('JSON.NUMPOWBY',key,'$.v',3)],
        ]
        for index,commands in enumerate(stages):
            stage_key=key+':'+str(index)
            for command in commands:
                command=tuple(stage_key if value==key else value for value in command)
                rows.append([index,'primary',command,primary.request(*command)])
            assert primary.request('SET','json:replication:barrier',index)==['+','OK']
            waited=primary.request('WAIT',1,5000)
            rows.append([index,'primary',('WAIT',1,5000),waited])
            assert waited==[':','1'],(index,waited,info(replica))
            rows.append([index,'primary',('history retained',),info(primary)['master_replid']==history])
            for command in [('JSON.GET',stage_key),('JSON.GET',stage_key,'FORMAT','EXPAND1','$'),
                            ('JSON.RESP',stage_key),('PEXPIRETIME',stage_key)]:
                left,right=primary.request(*command),replica.request(*command)
                rows.append([index,'primary query',command,left])
                rows.append([index,'replica',command,right])
    return rows


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server',required=True)
    parser.add_argument('--modules',required=True,type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output',required=True,type=Path)
    args=parser.parse_args()
    total=failed=compatibility_differences=accepted_write_checks=0
    with args.output.open('w') as out:
        with reference(args,'distribution') as first,reference(args,'distribution') as second:
            expected=flow(first,second,True)
            out.write(json.dumps({'scope':'reference','rows':expected})+'\n');out.flush()
        primary_answers={(phase,tuple(command)):answer for phase,role,command,answer in expected if role=='primary query'}
        reference_replica_divergences=sum(answer!=primary_answers[(phase,tuple(command))]
            for phase,role,command,answer in expected if role=='replica')
        if args.candidate:
            for mode in (None,'sync'):
                for direction in ('from-redis','to-redis','native'):
                    scope={'mode':mode or 'memory','direction':direction}
                    with tempfile.TemporaryDirectory() as directory, ExitStack() as stack:
                        root=Path(directory)
                        (root/'first').mkdir();(root/'second').mkdir()
                        first=stack.enter_context(reference(args,'distribution') if direction=='from-redis' else server(args.candidate,root/'first',mode))
                        second=stack.enter_context(reference(args,'distribution') if direction=='to-redis' else server(args.candidate,root/'second',mode))
                        with recording() as raw:
                            try:
                                actual=flow(first,second,direction=='from-redis')
                            finally:
                                out.write(json.dumps({'scope':scope,'raw_observations':raw})+'\n')
                                out.flush()
                        for left,right in zip(expected,actual,strict=True):
                            assert left[:3]==right[:3],(left[:3],right[:3])
                            phase,role,command,reference_answer=left
                            reliable=role=='replica'
                            wanted=primary_answers[(phase,tuple(command))] if reliable else reference_answer
                            exact=reference_answer==right[3]
                            equal=wanted==right[3]
                            total+=1;failed+=not equal
                            compatibility_differences+=not exact
                            accepted_write_checks+=reliable
                            out.write(json.dumps({'scope':scope,'phase':phase,'role':role,'request':command,
                                'contract':'accepted write propagation' if reliable else 'Redis 8.12 observed behavior',
                                'reference':reference_answer,'expected':wanted,'actual':right[3],
                                'matches_reference':exact,'contract_satisfied':equal})+'\n')
                        out.flush()
                        if mode and direction!='to-redis':
                            saved=[(command,reply) for _,role,command,reply in actual if role=='replica']
                            stack.close()
                            with server(args.candidate,root/'second',mode) as port, closing(Connection(port,3)) as recovered:
                                for command,wanted in saved:
                                    reply=recovered.request(*command)
                                    equal=reply==wanted
                                    total+=1;failed+=not equal
                                    out.write(json.dumps({'scope':scope,'phase':'durable reopen',
                                        'request':command,'expected':wanted,'actual':reply,
                                        'contract_satisfied':equal})+'\n')
                            out.flush()
    print(json.dumps({'observations':total or len(expected),'accepted_write_checks':accepted_write_checks,
        'observed_reference_differences':compatibility_differences,
        'reference_replication_divergences':reference_replica_divergences,'contract_failures':failed}),flush=True)
    assert failed==0
if __name__=='__main__':main()
