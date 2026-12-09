#!/usr/bin/env python3
"""Search registries and cursor lifetime through Redis flush and index removal."""
import argparse
from contextlib import ExitStack
import json
import pathlib
import tempfile
import time
from matrix import reference
from streams import server
from search_quality import info
from wire import Connection


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--candidate', required=True)
    p.add_argument('--redis-server', required=True)
    p.add_argument('--modules', type=pathlib.Path, required=True)
    args = p.parse_args()
    failed = False
    for mode in (None, 'sync-group'):
        for protocol in (2, 3):
            with ExitStack() as stack:
                tmp = pathlib.Path(stack.enter_context(tempfile.TemporaryDirectory()))
                ports = [stack.enter_context(server(args.candidate, tmp, mode)),
                         stack.enter_context(reference(args, 'distribution'))]
                clients = [Connection(port, protocol) for port in ports]
                for client in clients: stack.callback(client.close)
                for action, database in (('FLUSHDB', 0), ('FLUSHDB', 1), ('FLUSHALL', 1), ('FT.DROPINDEX', 0)):
                    cursors = [None, None]
                    def command(q, cursor=False):
                        nonlocal failed
                        responses = []
                        for i, client in enumerate(clients):
                            request = [cursors[i] if value == '<cursor>' else value for value in q]
                            response = client.request(*request)
                            if cursor:
                                cursors[i] = response[1][1][1]
                                response[1][1][1] = '1' if int(cursors[i]) else '0'
                            elif response[0] == '-' and cursors[i] is not None:
                                response[1] = response[1].replace(cursors[i], '<cursor>')
                            responses.append(response)
                        equal = responses[0] == responses[1]
                        failed |= not equal
                        print(json.dumps(dict(mode=mode or 'memory', protocol=protocol,
                                              action=action, database=database, request=q,
                                              candidate=responses[0], reference=responses[1], equal=equal)), flush=True)
                        if q[0] == 'FT.CREATE' and responses[1] == ['+', 'OK']:
                            deadline = time.monotonic() + 30
                            while info(clients[1].request('FT.INFO', q[1]))['indexing'] != [':', '0']:
                                if time.monotonic() > deadline: raise TimeoutError('initial index scan')
                                time.sleep(.01)
                    for q in [['SELECT', 0], ['FLUSHALL'], ['FUNCTION', 'FLUSH'],
                              ['FUNCTION', 'LOAD', '#!lua name=keep\nredis.register_function("keep",function() return 7 end)'],
                              ['FT.CREATE', 'i', 'SCHEMA', 'n', 'NUMERIC'],
                              ['HSET', 'a', 'n', 1], ['HSET', 'b', 'n', 2], ['HSET', 'c', 'n', 3],
                              ['FT.DICTADD', 'words', 'hello', 'world'], ['FT.ALIASADD', 'alias', 'i']]:
                        command(q)
                    command(['FT.AGGREGATE', 'i', '*', 'LOAD', 1, '@n', 'SORTBY', 2, '@n', 'ASC', 'WITHCURSOR', 'COUNT', 1], cursor=True)
                    command(['SELECT', database])
                    command([action, 'i'] if action == 'FT.DROPINDEX' else [action])
                    for q in [['FT._LIST'], ['FT.DICTDUMP', 'words'], ['FT.CURSOR', 'READ', 'i', '<cursor>'],
                              ['SELECT', 0], ['FT.SEARCH', 'alias', '*'], ['FCALL', 'keep', 0], ['DBSIZE'],
                              ['FT.CREATE', 'i', 'SCHEMA', 'n', 'NUMERIC'],
                              ['FT.CURSOR', 'READ', 'i', '<cursor>'], ['FT.CURSOR', 'READ', 'i', '<cursor>'],
                              ['FT.CURSOR', 'DEL', 'i', '<cursor>']]:
                        command(q)
    raise SystemExit(int(failed))


if __name__ == '__main__': main()
