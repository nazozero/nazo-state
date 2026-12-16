"""Chinese dictionary segmentation, expansion, mixed languages and token offsets."""
import json
from search_numeric_multivalue import main


def cases():
    yield ['FLUSHALL']
    yield ['FT.CREATE', 'i', 'LANGUAGE', 'chinese', 'LANGUAGE_FIELD', 'lang', 'STOPWORDS', 0,
           'SCHEMA', 't', 'TEXT', 'other', 'TEXT', 'n', 'TEXT', 'NOSTEM', 'id', 'NUMERIC', 'SORTABLE']
    documents = [
        ('研究生命起源', 't', 'chinese'), ('研究 生命 起源', 't', 'chinese'),
        ('生命起源研究', 't', 'chinese'), ('研究 海洋 生命 起源', 't', 'chinese'),
        ('研究生命起源', 'other', 'chinese'), ('研究生命起源', 'n', 'chinese'),
        ('研究生命起源', 't', 'english'), ('研究生命起源', 'n', 'english'),
        ('南京市长江大桥', 't', 'chinese'), ('南京市 长江大桥', 'other', 'chinese'),
        ('北京大学生前来应聘', 't', 'chinese'), ('香港繁體中文臺灣計算機學習簡體轉換', 't', 'chinese'),
        ('香港繁体中文台湾计算机学习简体转换', 't', 'english'),
        ('卡拉ok维生素B高3', 't', 'chinese'), ('B超X射线A股4S店3D打印K歌APP软件', 't', 'chinese'),
        ('北京123.45上海2026年12月10日', 't', 'chinese'),
        ('123公斤3.5千米15公里30.2度38.6℃12℉5分钟3小时2kg', 't', 'chinese'),
        ('Hello世界World', 't', 'chinese'), ('ＡＢＣ１２３中国ｄｅｆ４５６人民', 't', 'chinese'),
        ('北京\\,上海', 't', 'chinese'), ('foo\\.bar', 't', 'chinese'),
        ('😀中国🚗人民', 't', 'chinese'), ('😀中国🚗人民', 't', 'english'),
        ('中文 分词 北京 上海 研究 生命', 't', 'chinese'),
    ]
    for index, (sentence, field, language) in enumerate(documents):
        yield ['HSET', f'd:{index:02}', field, sentence, 'lang', language, 'id', index]
    queries = ['研究生命起源', '研究 生命 起源', '生命起源研究', '研究生命', '@t:研究生命起源',
               '@n:研究生命起源', '@t|n:研究生命起源', '@other:研究生命起源',
               '"研究生命起源"', '"研究 生命 起源"', '"生命 起源"',
               '@t:(研究生命起源)', '研究生命起源 北京', '研究生命起源|北京',
               '-研究生命起源', '~研究生命起源', '南京市长江大桥', '南京市', '长江大桥',
               '北京大学生前来应聘', '香港繁體中文', '香港繁体中文', '卡拉ok', '高3',
               'X射线', '3D打印', '2026年', '38\\.6℃', 'Hello世界World',
               'ＡＢＣ１２３', '北京\\,上海', 'foo\\.bar', '😀中国🚗人民', '中国', '国', '人民', '民']
    options = [[], ['VERBATIM'], ['LANGUAGE', 'english'], ['SLOP', 0], ['SLOP', 1], ['INORDER']]
    for query in queries:
        for option in options:
            yield ['FT.SEARCH', 'i', query, *option, 'NOCONTENT', 'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100, 'DIALECT', 2]
            yield ['FT.EXPLAIN', 'i', query, *option, 'DIALECT', 2]
    for query in ['研究生命起源', '研究 生命 起源', '@t:研究生命起源', '研究生命起源|南京市长江大桥', '北京', '国']:
        for scorer in ['BM25STD', 'TFIDF', 'BM25', 'DISMAX']:
            yield ['FT.SEARCH', 'i', query, 'WITHSCORES', 'EXPLAINSCORE', 'SCORER', scorer,
                   'NOCONTENT', 'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100, 'DIALECT', 2]
    yield ['FT.SYNUPDATE', 'i', 'cities', '北京', '上海']
    for query in ['北京', '上海', '北京上海', '@t:北京', '@n:北京']:
        yield ['FT.SEARCH', 'i', query, 'NOCONTENT', 'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100, 'DIALECT', 2]
        yield ['FT.EXPLAIN', 'i', query, 'DIALECT', 2]

    for stopwords in [None, ['the'], ['北京'], ['the', '北京']]:
        yield ['FLUSHALL']
        custom = [] if stopwords is None else ['STOPWORDS', len(stopwords), *stopwords]
        yield ['FT.CREATE', 'i', 'LANGUAGE', 'chinese', *custom, 'SCHEMA', 't', 'TEXT', 'id', 'NUMERIC', 'SORTABLE']
        for index, sentence in enumerate(['the\\!北京', '北京\\!the', '\\!北京', '北京\\!上海', 'the北京', 'the北京上海', '北京 上海']):
            yield ['HSET', f'd:{index:02}', 't', sentence, 'id', index]
        for query in ['the\\!北京', '北京\\!the', '\\!北京', '北京\\!上海', 'the北京', '北京上海', '北京', '上海']:
            yield ['FT.SEARCH', 'i', query, 'NOCONTENT', 'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100, 'DIALECT', 2]
            yield ['FT.EXPLAIN', 'i', query, 'DIALECT', 2]

    yield ['FLUSHALL']
    yield ['FT.CREATE', 'i', 'ON', 'JSON', 'LANGUAGE', 'chinese', 'STOPWORDS', 0,
           'SCHEMA', '$.t[*]', 'AS', 't', 'TEXT', '$.id', 'AS', 'id', 'NUMERIC', 'SORTABLE']
    for index, text in enumerate([['研究生命起源'], ['研究', '生命', '起源'], ['北京上海', '研究生命'],
                                  ['繁體中文', '简体中文'], ['foo\\.bar'], ['😀中国🚗人民']]):
        yield ['JSON.SET', f'd:{index:02}', '$', json.dumps(dict(t=text, id=index), ensure_ascii=False)]
    for query in ['研究生命起源', '研究生命', '"研究 生命 起源"', '繁體中文', '繁体中文', 'foo\\.bar', '国 民']:
        for suffix in [[], ['SLOP', 0], ['SLOP', 100], ['INORDER']]:
            yield ['FT.SEARCH', 'i', query, *suffix, 'NOCONTENT', 'SORTBY', 'id', 'ASC', 'DIALECT', 2]
            yield ['FT.AGGREGATE', 'i', query, 'LANGUAGE', 'chinese', 'LOAD', 1, '@__key',
                   'SORTBY', 2, '@__key', 'ASC', 'DIALECT', 2]


if __name__ == '__main__':
    main(cases)
