"""Indexed text and query stemming for every advertised Search language."""
from search_numeric_multivalue import main

WORDS = {
    'arabic': 'كتاب كتب مكتبة الكاتب كتابات أصدقاء',
    'armenian': 'գրքեր գրքերը գրքի գրքում երեխաներ երեխա',
    'basque': 'etxe etxea etxeak etxeetan etxetik lagunak',
    'catalan': 'cases casa llibres llibre menjant menjar',
    'chinese': '中文 分词 北京 上海 研究 生命',
    'danish': 'huse huset husene løb løber hestene',
    'dutch': 'paarden paard heden huizen huis vissen',
    'english': 'running run runs runner cats cat skies dying lying',
    'finnish': 'talo talossa talot talojen kaloja kala',
    'french': 'manger mange manges chevaux cheval maisons',
    'german': 'häuser haus häusern laufen läuft laufende',
    'greek': 'άνθρωπος ανθρώπου άνθρωποι εργάζομαι σπίτια σπίτι',
    'hindi': 'किताब किताबें किताबों लड़का लड़के लड़कों',
    'hungarian': 'ház házak házban házakban kutya kutyák',
    'indonesian': 'baca membaca dibaca pembaca makanan makan',
    'irish': 'gcarr carr gcarraí cailíní cailín bhfear',
    'italian': 'mangiare mangiando mangia gatti gatto case',
    'lithuanian': 'namas namai namuose namų knyga knygos',
    'malay': 'baca membaca dibaca pembaca makanan makan',
    'nepali': 'किताब किताबहरू किताबमा घर घरमा मानिसहरू',
    'norwegian': 'hus huset husene hester hest løpende',
    'portuguese': 'correr correndo casas casa cães cão',
    'romanian': 'casă case casele copil copii copiilor',
    'russian': 'кошка кошки кошками бег бегать бегущий',
    'serbian': 'кућа куће кућама град градови kućama',
    'spanish': 'casas casa corriendo correr perros perro',
    'swedish': 'hus huset husen bilar bil löpande',
    'tagalog': 'araw-araw kanyang mangangaso kinakain pagkain tumatakbo takbuhan '
               'pinakamaganda makapagbigay nakikipaglaro pangangarap kabuhayan '
               'alipin buhangin dinamita kailangan kalakal kampanya running',
    'tamil': 'புத்தகம் புத்தகங்கள் மரம் மரங்கள் குழந்தை குழந்தைகள்',
    'turkish': 'ev evler evlerden eviniz çocuk çocuklar',
    'yiddish': 'הויז הייזער קינדער קינד מענטשן מענטש',
}


def cases():
    for language, raw in WORDS.items():
        words = raw.split()
        yield ['FLUSHALL']
        yield ['FT.CREATE', 'i', 'LANGUAGE', language, 'STOPWORDS', 0,
               'SCHEMA', 't', 'TEXT', 'id', 'NUMERIC', 'SORTABLE']
        for index, word in enumerate(words):
            yield ['HSET', f'd:{index}', 't', word, 'id', index]
        for word in words:
            for lang in [[], ['LANGUAGE', 'english'], ['LANGUAGE', language.upper()]]:
                yield ['FT.SEARCH', 'i', word, *lang, 'NOCONTENT', 'SORTBY', 'id', 'ASC', 'DIALECT', 2]
                yield ['FT.EXPLAIN', 'i', word, *lang, 'DIALECT', 2]
            yield ['FT.AGGREGATE', 'i', word, 'LANGUAGE', language, 'LOAD', 1, '@__key',
                   'SORTBY', 2, '@__key', 'ASC', 'DIALECT', 2]
    yield ['FLUSHALL']
    yield ['FT.CREATE', 'i', 'LANGUAGE', 'french', 'LANGUAGE_FIELD', 'lang', 'STOPWORDS', 0,
           'SCHEMA', 't', 'TEXT', 'id', 'NUMERIC', 'SORTABLE']
    for index, language in enumerate(['english', 'french', 'spanish', 'unknown', 'ENGLISH', 'tagalog']):
        yield ['HSET', f'd:{index}', 't', 'running', 'lang', language, 'id', index]
    for language in ['english', 'french', 'spanish', 'tagalog']:
        for word in ['run', 'running', 'runni']:
            yield ['FT.SEARCH', 'i', word, 'LANGUAGE', language, 'NOCONTENT', 'SORTBY', 'id', 'ASC']


if __name__ == '__main__':
    main(cases)
