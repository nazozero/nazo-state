"""IDMP lookup, dump filtering, background expiry and recovery on real sockets."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from hash_expiry import reference
from stream_rdb import mapping
from streams import server
from wire import Connection


FUTURE = 3333333333333
FIELDS = ('pids-tracked', 'iids-tracked', 'iids-added', 'iids-duplicates')
ATOMIC = """
local function stats(key)
  local info=redis.call('XINFO','STREAM',key)
  local fields={}
  for i=1,#info,2 do fields[info[i]]=info[i+1] end
  return {fields['pids-tracked'],fields['iids-tracked'],
          fields['iids-added'],fields['iids-duplicates']}
end
redis.call('DEL',KEYS[1],KEYS[2])
redis.call('XADD',KEYS[1],'1-0','f','first')
redis.call('XADD',KEYS[1],'2-0','f','second')
redis.call('XCFGSET',KEYS[1],'IDMP-DURATION',600,'IDMP-MAXSIZE',8)
redis.call('PEXPIREAT',KEYS[1],ARGV[1])
local recorded=redis.call('XIDMPRECORD',KEYS[1],'producer','chosen','1-0')
local duplicate=redis.call('XADD',KEYS[1],'IDMP','producer','chosen','*','f','ignored')
local before=stats(KEYS[1])
local dump=redis.call('DUMP',KEYS[1])
redis.call('RESTORE',KEYS[2],0,dump)
return {recorded,duplicate,before,stats(KEYS[1]),stats(KEYS[2])}
"""


def stats(client, key):
    info = mapping(client.request('XINFO', 'STREAM', key))
    return [info[field] for field in FIELDS]


def lifecycle(port, protocol, active, pause=False):
    key = f'idmp-lifecycle/{protocol}/{active}/{pause}'
    with closing(Connection(port, protocol)) as client:
        assert client.request('DEBUG', 'SET-ACTIVE-EXPIRE', active) == ['+', 'OK']
        atomic = client.request('EVAL', ATOMIC, 2, key, key + '/dump', FUTURE)
        assert atomic[0] == '*', atomic
        # One atomic command makes the old-ID lookup deterministic: maintenance
        # cannot run between registration, deduplication and the dump snapshot.
        assert atomic[1][1] == ['$', b'1-0'.hex()], atomic
        assert atomic[1][2] == atomic[1][3] == ['*', [[':', '1']] * 4], atomic
        assert atomic[1][4] == ['*', [[':', '0'], [':', '0'], [':', '1'], [':', '1']]], atomic
        if pause:
            assert client.request('CLIENT', 'PAUSE', 5000, 'WRITE') == ['+', 'OK']
        deadline = time.monotonic() + 4
        while True:
            expired = stats(client, key)
            if expired[1] == [':', '0']:
                break
            if time.monotonic() >= deadline:
                raise AssertionError(('IDMP maintenance did not expire an old mapping', active, expired))
            time.sleep(.02)
        assert expired == [[':', '0'], [':', '0'], [':', '1'], [':', '1']], expired
        if pause:
            assert client.request('CLIENT', 'UNPAUSE') == ['+', 'OK']
        append = client.request('XADD', key, 'IDMP', 'producer', 'chosen', '*', 'f', 'new')
        duplicate = client.request('XADD', key, 'IDMP', 'producer', 'chosen', '*', 'f', 'ignored')
        assert append == duplicate and append[0] == '$' and append[1] != b'1-0'.hex(), (append, duplicate)
        after = stats(client, key)
        assert after == [[':', '1'], [':', '1'], [':', '2'], [':', '2']], after
        ttl = client.request('PEXPIRETIME', key)
        length = client.request('XLEN', key)
        assert ttl == [':', str(FUTURE)] and length == [':', '3'], (ttl, length)
        assert client.request('DEBUG', 'SET-ACTIVE-EXPIRE', 1) == ['+', 'OK']
        return [atomic, expired, after, ttl, length], (key, after)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('redis-server', 'nazo-server'):
        parser.add_argument('--' + name, required=True, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    checked = 0
    with reference(args) as redis_port:
        expected = {(protocol, active, pause): lifecycle(redis_port, protocol, active, pause)[0]
                    for protocol in (2, 3) for active, pause in ((0, False), (1, False), (1, True))}
        for mode in (None, 'write-group', 'sync-group'):
            with TemporaryDirectory() as directory:
                directory = Path(directory)
                reopen = []
                with server(args.nazo_server, directory, mode,
                            extra_args=('--enable-debug-command', 'yes')) as nazo_port:
                    for (protocol, active, pause), before in expected.items():
                        actual, state = lifecycle(nazo_port, protocol, active, pause)
                        assert actual == before, (mode, protocol, active, pause, before, actual)
                        checked += len(actual)
                        reopen.append((protocol, state))
                if mode:
                    with server(args.nazo_server, directory, mode) as nazo_port:
                        for protocol, (key, before) in reopen:
                            with closing(Connection(nazo_port, protocol)) as client:
                                assert stats(client, key) == before
                                assert client.request('PEXPIRETIME', key) == [':', str(FUTURE)]
                                assert client.request('XLEN', key) == [':', '3']
                                checked += 3
    print(json.dumps({'stream_idmp_lifecycle_checks': checked, 'differences': 0,
                      'modes': ['memory', 'write-group', 'sync-group'], 'protocols': [2, 3]}), flush=True)


if __name__ == '__main__':
    main()
