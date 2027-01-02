part of '../nazo_state.dart';

enum NazoDocument { hash, json }

enum NazoField { text, numeric, tag, geo }

final class NazoSearchResult {
  const NazoSearchResult(this.total, this.hits);
  final int total;
  final List<({Uint8List key, double score})> hits;
}

extension NazoSearch on NazoState {
  /// The map keys are hash fields or JSON paths. Supply aliases for JSON paths
  /// when you want shorter field names in the query.
  Future<void> createIndex(
    String name, {
    required Map<String, NazoField> fields,
    NazoDocument on = NazoDocument.hash,
    String prefix = '',
    Map<String, String> aliases = const {},
  }) async {
    await execute('ft.create', [
      utf8.encode(name),
      utf8.encode(on.name),
      utf8.encode(prefix),
      for (final field in fields.entries) ...[
        utf8.encode(field.key),
        utf8.encode(aliases[field.key] ?? field.key),
        utf8.encode(field.value.name),
      ],
    ]);
  }

  Future<void> dropIndex(String name) async {
    await execute('ft.drop', [utf8.encode(name)]);
  }

  Future<List<String>> listIndexes() async {
    final rows = await execute('ft.list', const []) as List;
    return [for (final row in rows) _values.decode<String>(row as Uint8List)];
  }

  Future<NazoSearchResult> search(
    String name,
    String query, {
    int offset = 0,
    int limit = 10,
  }) async {
    final rows =
        await execute('ft.search', [
              utf8.encode(name),
              utf8.encode(query),
              _number(offset),
              _number(limit),
            ])
            as List;
    return NazoSearchResult(rows.first as int, [
      for (final hit in rows.skip(1).cast<List>())
        (key: hit[0] as Uint8List, score: double.parse(hit[1] as String)),
    ]);
  }
}
