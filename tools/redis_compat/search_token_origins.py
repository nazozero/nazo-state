"""Original punctuation markers and generated search terms share posting bytes.

Verify their actual scores, frequencies and document lengths, with and without
stemming and integer field weights. EXPLAINSCORE exposes average document length;
FT.INFO's allocation/posting gauges retain each implementation's actual values.
"""

from search_diff import repeat
from search_info import normalize


def commands():
 for nostem in (False,True):
  for weight in (1,5):
   yield ['FLUSHALL']
   yield ['FT.CREATE','i','STOPWORDS',0,'SCHEMA','t','TEXT','WEIGHT',weight,*(['NOSTEM'] if nostem else []),'n','NUMERIC','SORTABLE']
   yield ['FT.SYNUPDATE','i','grp','running','jogging']
   for n,t in enumerate(['hello',r'\+hello',r'\<hello',r'\~grp',r'\+\@grp','running','jogging','hello hello']):
    yield ['HSET',f'd:{n}','t',t,'n',n]
   yield ['FT.INFO','i']
   for q in [r'@t:"hello"',r'@t:"\+hello"',r'@t:"\<hello"',r'@t:"\~grp"',r'@t:"\+\@grp"','@t:*grp','@t:*ello']:
    for extra in ([],['EXPLAINSCORE']):
     yield ['FT.SEARCH','i',q,'WITHSCORES','NOCONTENT','SORTBY','n','ASC',*extra,'DIALECT',2]


if __name__ == '__main__':
    repeat(__doc__, commands, {'FT.INFO': normalize})
