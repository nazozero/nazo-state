@TestOn('vm')
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:nazo_state/nazo_state.dart';
import 'package:test/test.dart';

Uint8List b(String s) => utf8.encode(s);

void main() {
  for (final mode in NazoMode.values) {
    test('$mode indexes follow mutations, transactions and recovery', () async {
      final dir = await Directory.systemTemp.createTemp('nazo-index-');
      addTearDown(() => dir.delete(recursive: true));
      final options = NazoOptions(
        mode: mode,
        background: mode != NazoMode.memory,
        path: mode == NazoMode.memory ? null : dir.path,
        cacheBytes: mode == NazoMode.tiered ? 8192 : 0,
      );
      var db = await NazoState.open(options);
      addTearDown(() => db.close());
      final first = Uint8List.fromList([...b('h:'), 255, 0]);
      final second = b('h:2');
      final reserved = Uint8List.fromList([255, ...b('FT')]);
      await db.set(reserved, b('user'));
      await db.setHash(first, {'title': b('rust book'), 'price': b('14')});
      await db.createIndex(
        'books',
        prefix: 'h:',
        fields: {
          'title': NazoField.text,
          'price': NazoField.numeric,
          'lang': NazoField.tag,
        },
      );
      await db.setHash('h:2', {
        'title': 'rust guide',
        'price': 30,
        'lang': 'en',
      });
      expect(await db.getField<int>(second, 'price'), 30);
      await db.setHash(b('hidden'), {'title': b('rust')});
      expect(await db.getField(first, 'price'), b('14'));
      final page = await db.search('books', 'rust', offset: 1, limit: 1);
      expect(page.total, 2);
      expect(page.hits.single.score.isFinite, isTrue);
      expect(
        (await db.search('books', '@price:[10 20]')).hits.single.key,
        first,
      );
      expect((await db.search('books', '@lang:{en}')).hits.single.key, second);
      await db.transaction((tx) => tx.set(first, b('gone')));
      expect((await db.search('books', 'rust')).hits.single.key, second);

      final doc = b('doc:1');
      await db.createIndex(
        'docs',
        prefix: 'doc:',
        on: NazoDocument.json,
        fields: {r'$.title': NazoField.text},
        aliases: {r'$.title': 'title'},
      );
      await db.setJson(doc, {'title': 'hello'});
      expect(await db.getJson(doc), {'title': 'hello'});
      expect((await db.search('docs', '@title:hello')).hits.single.key, doc);
      await db.setJson(doc, 'world', path: r'$.title');
      expect((await db.search('docs', 'hello')).total, 0);

      if (mode != NazoMode.memory) {
        await db.checkpoint();
        await db.close();
        db = await NazoState.open(options);
      }
      expect(await db.get(reserved), b('user'));
      expect(await db.listIndexes(), unorderedEquals(['books', 'docs']));
      expect((await db.search('docs', 'world')).hits.single.key, doc);
      expect((await db.search('books', 'rust')).hits.single.key, second);
      await db.setMany([(second, b('overwritten'))]);
      expect((await db.search('books', 'rust')).total, 0);
      await db.delete(doc);
      expect((await db.search('docs', 'world')).total, 0);
      const other = '\ufeffbooks';
      await db.createIndex(other, fields: {'title': NazoField.text});
      final names = await db.listIndexes();
      expect(names, unorderedEquals(['books', 'docs', other]));
      await db.dropIndex(names.singleWhere((name) => name == other));
      expect(await db.listIndexes(), unorderedEquals(['books', 'docs']));
      await db.dropIndex('books');
      await db.dropIndex('docs');
      expect(await db.listIndexes(), isEmpty);
      await expectLater(db.search('books', '*'), throwsException);
    });
  }
}
