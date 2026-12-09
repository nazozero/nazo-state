"""JSON reply formats and ARRPOP argument phases, including typed-array values."""


def cases(protocol):
    key = 'json:formats'
    value = '{"a":[0.3,0.1],"s":"hello","obj":{"n":3},"t":true,"z":null}'
    yield 'JSON format setup', ('JSON.SET', key, '$', value, 'FPHA', 'FP16')
    for reply in ('STRING', 'EXPAND1', 'EXPAND', 'STRINGS', 'expand', 'expand1', 'string', 'invalid'):
        for path in ('.', '$', '$.a', '$.a[0]', '$.s', '$.t', '$.z', '$.missing', '$.a.first()'):
            yield 'JSON GET reply format', ('JSON.GET', key, 'FORMAT', reply, path)
    for command in [
        ('JSON.GET', key, '$.a', 'FORMAT', 'EXPAND1'),
        ('JSON.GET', key, 'FORMAT', 'EXPAND1', '$.a', '$.s'),
        ('JSON.GET', key, 'FORMAT', 'EXPAND1', '$.a', 'INDENT', ' ', 'NEWLINE', '\n'),
        ('JSON.GET', key, 'NOESCAPE', '$.s'),
        ('JSON.GET', key, '$.s', 'NOESCAPE'),
        ('JSON.GET', key, 'FORMAT'),
    ]:
        yield 'JSON GET format admission', command
    values = ['[1,true,null,"hello",{"x":2},[0.3,0.1]]',
              '{"a":[[0.3,0.1]],"b":[7],"c":[]}', '[0.3,0.1]']
    for value in values:
        for reply in ('default', 'STRINGS', 'EXPAND1', 'EXPAND', 'STRING', 'expand'):
            options = () if reply == 'default' else ('FORMAT', reply)
            for path in ('.', '$', '$.*'):
                for index in (0, -1, 'bad'):
                    yield 'JSON pop format setup', ('JSON.SET', key, '$', value, 'FPHA', 'FP16')
                    yield 'JSON pop reply format', ('JSON.ARRPOP', key, *options, path, index)
                    yield 'JSON pop retained contents', ('JSON.GET', key)
    for arguments in [('FORMAT',), ('FORMAT', 'STRINGS'), ('FORMAT', 'EXPAND'),
                      ('FORMAT', 'invalid'), ('$', 0, 'ignored'),
                      ('FORMAT', 'EXPAND1', '$', 0, 'ignored')]:
        yield 'JSON pop argument setup', ('JSON.SET', key, '$', '[1,2]')
        yield 'JSON pop argument admission', ('JSON.ARRPOP', key, *arguments)
        yield 'JSON pop argument result', ('JSON.GET', key)


    for hint in ('FP16', 'BF16', 'FP32', 'FP64'):
        yield 'JSON format precision setup', ('JSON.SET', key, '$', '{"v":[0.3,0.1],"s":"é"}', 'FPHA', hint)
        for options in ((), ('INDENT', ' ', 'NEWLINE', '\n', 'SPACE', ' ')):
            for paths in (('$',), ('$.v',), ('$.v[0]',), ('$.v', '$.s')):
                yield 'JSON format precision', ('JSON.GET', key, 'FORMAT', 'EXPAND1', *paths, *options)
    for setup in (None, 'wrong', 'json'):
        yield 'JSON format admission setup', ('DEL', key)
        if setup == 'wrong':
            yield 'JSON format admission setup', ('SET', key, 'ordinary')
        elif setup == 'json':
            yield 'JSON format admission setup', ('JSON.SET', key, '$', '[1]')
        for args in [('FORMAT', 'EXPAND'), ('FORMAT', 'EXPAND1', 'bad['),
                     ('FORMAT', 'STRINGS', '$'), ('FORMAT', 'invalid', '$'),
                     ('FORMAT', 'STRING', '$')]:
            yield 'JSON format admission precedence', ('JSON.ARRPOP', key, *args)
    key = 'json:formats:scope'
    label = 'JSON format scoped command'
    yield label, ('JSON.SET', key, '$', '[true, [0.3,0.1]]', 'FPHA', 'FP16')
    yield label, ('MULTI',)
    yield label, ('JSON.GET', key, 'FORMAT', 'EXPAND1', '$')
    yield label, ('JSON.ARRPOP', key, 'FORMAT', 'EXPAND', '$', -1, 'ignored')
    yield label, ('JSON.GET', key)
    yield label, ('EXEC',)
    yield label, ('EVAL', "return redis.call('JSON.ARRPOP',KEYS[1],'FORMAT','EXPAND1','$',0)", 1, key)

    yield label, ('JSON.SET', key, '$', '[true, [0.3,0.1]]', 'FPHA', 'FP16')
    yield label, ('EVAL', "redis.setresp(3); return redis.call('JSON.ARRPOP',KEYS[1],'FORMAT','EXPAND1','$',-1)", 1, key)


def watch_behavior(port, protocol):
    from contextlib import closing
    from wire import Connection
    rows = []
    key = 'json:formats:watched'
    with closing(Connection(port, protocol)) as client, closing(Connection(port, protocol)) as watcher:
        def observe(command, connection=client):
            rows.append(('JSON format write-open phase', command, connection.request(*command)))
        for source in (None, 'wrong', 'json'):
            for args in [('FORMAT', 'STRING', '$'), ('FORMAT', 'invalid', '$'),
                         ('FORMAT', 'STRINGS', '$'), ('FORMAT', 'EXPAND'),
                         ('FORMAT', 'EXPAND1', 'bad['), ('FORMAT', 'EXPAND1', '$')]:
                observe(('DEL', key))
                if source == 'wrong':
                    observe(('SET', key, 'ordinary'))
                elif source == 'json':
                    observe(('JSON.SET', key, '$', '[[0.3,0.1]]', 'FPHA', 'FP16'))
                if source:
                    observe(('PEXPIREAT', key, 4000000000000))
                observe(('WATCH', key), watcher)
                observe(('JSON.ARRPOP', key, *args))
                observe(('MULTI',), watcher)
                observe(('PING',), watcher)
                observe(('EXEC',), watcher)
                observe(('JSON.GET', key))
                observe(('PEXPIRETIME', key))
    return rows


if __name__ == '__main__':
    from json_projection import main
    main(cases, watch_behavior, [('JSON format recovery', ('JSON.GET', 'json:formats:scope'))])
