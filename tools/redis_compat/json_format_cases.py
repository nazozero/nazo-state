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

