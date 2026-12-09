"""Type-preserving deque edits beneath document prefixes, including expired hashes."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from search_indexed_expiry import reference
from streams import server
from wire import Connection


def exercise(port, version):
    rows = []
    with closing(Connection(port, version)) as c:
        def q(*args):
            answer = c.request(*args)
            rows.append((args[0], answer))
            return answer
        assert q('DEBUG', 'SET-ACTIVE-EXPIRE', 0) == ['+', 'OK']
        assert q('FT.CREATE', 'lists-index', 'ON', 'HASH', 'PREFIX', 1, 'mixed:', 'SCHEMA', 'title', 'TEXT') == ['+', 'OK']
        q('HSET', 'mixed:document', 'title', 'visible')
        q('RPUSH', 'mixed:list', *[bytes([i % 251]) * (1 + i % 33) for i in range(256)])
        q('PEXPIREAT', 'mixed:list', 1900000000000)
        q('BLESS', 'SET', 'mixed:list', 'NO-EVICT')
        for scope in ('direct', 'lua', 'exec'):
            if scope == 'direct':
                for i in range(64):
                    assert c.request('LPUSH', 'mixed:list', f'{scope}-{i}')[0] == ':'
                    assert c.request('RPOP', 'mixed:list')[0] == '$'
            elif scope == 'lua':
                q('EVAL', "for i=0,63 do redis.call('LPUSH',KEYS[1],'lua-'..i);redis.call('RPOP',KEYS[1]);end;return redis.call('LLEN',KEYS[1])", 1, 'mixed:list')
            else:
                c.request('MULTI')
                for i in range(64):
                    c.request('LPUSH', 'mixed:list', f'{scope}-{i}')
                    c.request('RPOP', 'mixed:list')
                q('EXEC')
            q('LRANGE', 'mixed:list', 0, -1)
            q('PEXPIRETIME', 'mixed:list')
            q('BLESS', 'GET', 'mixed:list')
            q('FT.SEARCH', 'lists-index', '*', 'NOCONTENT')
            q('EVAL', "local e=redis.pcall('LPUSH',KEYS[1],'bad');return e.err and 1 or 0", 1, 'mixed:document')
            for create in (False, True):
                q('HSET', 'mixed:expired', 'title', 'retired')
                c.request('PEXPIRE', 'mixed:expired', 10)
                time.sleep(.03)
                command = 'LPUSH' if create else 'LPUSHX'
                if scope == 'direct':
                    q(command, 'mixed:expired', 'new')
                elif scope == 'lua':
                    q('EVAL', "return redis.call(ARGV[1],KEYS[1],'new')", 1, 'mixed:expired', command)
                else:
                    c.request('MULTI')
                    c.request(command, 'mixed:expired', 'new')
                    q('EXEC')
                q('FT.SEARCH', 'lists-index', 'retired', 'NOCONTENT')
                q('TYPE', 'mixed:expired')
                q('DEL', 'mixed:expired')
        state = [c.request('LRANGE', 'mixed:list', 0, -1), c.request('FT.SEARCH', 'lists-index', '*', 'NOCONTENT'), c.request('BLESS', 'GET', 'mixed:list')]
    return rows, state


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--redis-server', required=True)
    p.add_argument('--modules', type=Path, required=True)
    p.add_argument('--nazo-server')
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    checks = differences = 0
    receipts = []
    for version in (2, 3):
        with reference(args) as port:
            expected, reference_state = exercise(port, version)
        if not args.nazo_server:
            receipts.append(dict(version=version, reference=expected, state=reference_state))
            continue
        for mode in (None, 'write-group', 'sync-group'):
            with TemporaryDirectory() as directory:
                root = Path(directory)
                with server(args.nazo_server, root, mode, ['--enable-debug-command', 'yes']) as port:
                    actual, state = exercise(port, version)
                if mode:
                    with server(args.nazo_server, root, mode) as port, closing(Connection(port, version)) as c:
                        reopened = [c.request('LRANGE', 'mixed:list', 0, -1), c.request('FT.SEARCH', 'lists-index', '*', 'NOCONTENT'), c.request('BLESS', 'GET', 'mixed:list')]
                        assert state == reopened, (state, reopened)
                        checks += 1
            assert len(expected) == len(actual)
            for index, (left, right) in enumerate(zip(expected, actual)):
                checks += 1
                if left != right:
                    differences += 1
                    print(json.dumps(dict(version=version, mode=mode, index=index, reference=left, candidate=right)), flush=True)
            receipts.append(dict(version=version, mode=mode or 'memory', observations=len(actual), state_equal=state == reference_state))
            assert state == reference_state
    args.output.write_text(json.dumps(dict(checks=checks, differences=differences, receipts=receipts), separators=(',', ':')) + '\n')
    print(json.dumps(dict(checks=checks, differences=differences)))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
