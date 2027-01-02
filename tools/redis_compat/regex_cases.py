"""Pure Rust byte-expression compatibility against actual Redis ARGREP."""
import argparse
import itertools
import json
from pathlib import Path
import random
import subprocess
import tempfile
from servers import reference, running
from wire import Connection


def corpus(samples):
    rng = random.Random(81215803)
    values = [b'', b'hello', b'HELLO', b'Hello world', b'123', b'a\nb\nc',
              b'a\0tail', b'a\0b', b'\0a', b'\xffa\0', b'!foo!', b'[.*',
              '中文ÄÉ'.encode(), b' foo ', b'FOO_bar', b'word-word',
              *[bytes([i]) for i in range(256)]]
    values += [bytes(x) for n in range(2, 5) for x in itertools.product(b'aA!\0\n', repeat=n)]
    values += [bytes(x) for n in range(2, 5) for x in itertools.product(b'aAbB', repeat=n)]
    values += [b'abbb', b'ababc', b'aBc', b'ABC', b'abc\0tail', b'bb\0', b'AB\n']
    values += [rng.randbytes(rng.randrange(0, 48)) for _ in range(128)]
    values = list(dict.fromkeys(values))
    patterns = [b'', b'a', b'.', b'^', b'$', b'^$', b'.*', b'*', b'+', b'?', b'{2}',
                b'a**', b'a++', b'a?*', b'a???', b'a*?', b'a*??', b'a{1}*',
                b'a{1}{2}', b'a{1,3}', b'a{,3}', b'a{,}', b'a{}', b'a{ }',
                b'a{1', b'a{a}', b'a{256}', b'a{2,1}', b'a{3,}', b'a{0}',
                b'a{1 2}', b'a{1+1}', b'a{~1}', b'a{1i+2d+3s<4}',
                b'a{1,+2}', b'a{#}', b'a{1}?', b'a{1}??', b'a{1}?',
                b'()', b'(a)', b')', b'a)b', b'(a', b'((a))', b'(|)', b'a|', b'|a',
                br'\1', br'(a)\1', br'\0', br'\2(a)(b)', br'(?:a)\1', br'\9',
                b'[', b'[]', b'[^]', b'[]a]', b'[a-]', b'[-a]', b'[a-b-c]',
                b'[b-a]', b'[[:digit:]]', b'[[:alpha:]]', b'[[:not:]]',
                b'[[:alpha]', b'[[:alpha:x]', b'[[.a.]]', b'[[=a=]]',
                b'[a&&b]', b'[[ab]]', br'[\n]', br'[\\]', b'[\0-\xff]',
                br'\d+', br'\w', br'\W', br'\s', br'\S', br'\D',
                br'\b', br'\B', br'\<', br'\>', br'\b!', br'\B!',
                br'\x', br'\xg', br'\x1', br'\x61', br'\x{61}', br'\x{}',
                br'\x{100}', br'\x{123456789}', br'\x{zz}', br'\x{1',
                b'\\', br'\u1234', br'\A', br'\a', br'\v', br'\n',
                br'\Q[.*\E', br'\Q[.*', br'\Qab\E+', br'a\Qbc\E{2}',
                br'(?i)a', br'(?i:a)A', br'(?i:a)|A', br'(?i)a|b',
                br'(?-i:a)', br'(?#comment)a', br'(?i#comment)a', br'(?U)a+',
                br'(?r)ab', br'(?n)^b$', br'(?n:[^a])', br'(?n)a.b',
                br'(?n:a).b', br'(?=a)', br'(?x)a', br'(?i)', br'(?i',
                br'a$\0', b'a$\0', br'a\b\0', br'a\B\0', br'(a|b){2}',
                br'(a){~1}\1', br'(?i)^\a$', br'(?i)^\x61$',
                br'^(\x61b|\x61c)$', br'^(\x61|\x62)c$', br'^\A{1}$',
                br'(\B|a?)', br'(\B|a?)+', br'\B|a*', br'\B|(?:a?|b?){2}',
                br'(\B|^)a?', br'(a?|\B)b', br'(a?\B|b?)c',
                br'(?i:\x61)', br'(?i:\x61)\x61', br'(\b|\B)?']
    for name in ('alnum','alpha','ascii','blank','cntrl','digit','graph',
                 'lower','print','punct','space','upper','xdigit'):
        patterns += [f'[[:{name}:]]'.encode(), f'[^[:{name}:]]'.encode()]
    atoms = [b'a', b'A', b'b', b'.', b'[\0a-z]', b'[^a]', b'[a-z]', b'[A-Z]',
             b'[[:alpha:]]', br'\d', br'\w', br'\s', br'\W', br'\D',
             br'\b', br'\B', br'\<', br'\>', b'^', b'$', br'\x00', br'\x61',
             br'\A', b'\xff', b'(a|b)', b'(a|)', b'(?:aB)', b'(?i:aB)',
             b'(?n:.)', b'()', br'\Q.*\E']
    suffixes = [b'', b'*', b'+', b'?', b'{0,2}', b'{1,3}', b'{2}', b'??']
    for _ in range(samples):
        pieces = [rng.choice(atoms) + rng.choice(suffixes) for _ in range(rng.randrange(1, 5))]
        pattern = rng.choice([b'', b'(?i)', b'(?n)', b'(?in)']) + b''.join(pieces)
        if rng.randrange(4) == 0:
            pattern += b'|' + rng.choice(atoms)
        patterns.append(pattern)
    # Bounded syntax combinations validate errors without expanding large NFAs.
    punctuation = [b'a', b'(', b')', b'|', b'[', b']', b'\\', b'*', b'?', b'{', b'1', b'}', b':']
    for _ in range(samples // 3):
        patterns.append(b''.join(rng.choices(punctuation, k=rng.randrange(1, 9))))
    return values, list(dict.fromkeys(patterns))


def cases(version, samples=24):
    values, patterns = corpus(samples)
    key = f'p{version}:regex'
    label = 'byte expression syntax and binary matching'
    yield label, ['DEL', key]
    yield label, ['ARINSERT', key, *values]
    for pattern in patterns:
        for nocase in (False, True):
            yield label, ['ARGREP', key, '-', '+', 'RE', pattern, *(['NOCASE'] if nocase else [])]
    yield label, ['DEL', key]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--redis-server', required=True)
    target = p.add_mutually_exclusive_group(required=True)
    target.add_argument('--candidate')
    target.add_argument('--probe', help='isolated Rust expression probe; TCP remains the final gate')
    p.add_argument('--samples', type=int, default=1000)
    args = p.parse_args()
    total = differences = 0
    with reference(args, 'bare') as redis:
        if args.probe:
            values, patterns = corpus(args.samples)
            child = subprocess.Popen([args.probe], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
            left = Connection(redis)
            assert left.request('ARINSERT', 'regex', *values)[0] == ':'
            try:
                for pattern in patterns:
                    for nocase in (False, True):
                        expected = left.request('ARGREP', 'regex', '-', '+', 'RE', pattern,
                                                *(['NOCASE'] if nocase else []))
                        child.stdin.write(' '.join([pattern.hex() or '-', str(int(nocase)),
                                                   *[v.hex() or '-' for v in values]]) + '\n')
                        child.stdin.flush()
                        response = child.stdout.readline().rstrip('\n')
                        if response.startswith('err '):
                            actual = ['-', response[4:]]
                        elif response.startswith('ok '):
                            actual = ['*', [[':', i] for i in response[3:].split(',') if i]]
                        else:
                            raise RuntimeError(f'probe terminated: {response!r}')
                        total += 1
                        if expected != actual:
                            differences += 1
                            # Store only differing members, with their actual byte values.
                            detail = {}
                            if expected[0] == actual[0] == '*':
                                a = {int(i[1]) for i in expected[1]}
                                b = {int(i[1]) for i in actual[1]}
                                detail = dict(reference_only=[values[i].hex() for i in sorted(a-b)],
                                              candidate_only=[values[i].hex() for i in sorted(b-a)])
                            else:
                                detail = dict(reference=expected, candidate=actual)
                            print(json.dumps(dict(pattern=pattern.hex(), nocase=nocase, **detail)), flush=True)
            finally:
                left.close()
                child.stdin.close()
                child.wait(timeout=10)
        else:
            with tempfile.TemporaryDirectory() as tmp, running([args.candidate, '127.0.0.1:0'], Path(tmp)) as port:
                for version in (2, 3):
                    left, right = Connection(redis, version), Connection(port, version)
                    try:
                        for case, command in cases(version, args.samples):
                            expected, actual = left.request(*command), right.request(*command)
                            total += 1
                            if expected != actual:
                                differences += 1
                                print(json.dumps(dict(resp=version, case=case, request=[
                                    v.hex() if isinstance(v, bytes) else v for v in command],
                                    reference=expected, candidate=actual)), flush=True)
                    finally:
                        left.close()
                        right.close()
    print(json.dumps(dict(observations=total, differences=differences)))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
