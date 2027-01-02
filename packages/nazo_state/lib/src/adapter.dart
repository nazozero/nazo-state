import 'dart:convert';
import 'dart:typed_data';

import '../model_codec.dart';

/// Marks a model for the optional nazo_state_generator development tool.
final class NazoModel {
  const NazoModel();
}

typedef _Binary<T> = ({
  Uint8List Function(T) encode,
  T Function(Uint8List) decode,
});

typedef _Generated<T> = ({
  void Function(ModelWriter, T) write,
  T Function(Uint8List) read,
  Type viewType,
  Object Function(Uint8List) view,
});

/// A per-database mapping. Its callbacks run on the calling isolate.
final class NazoAdapter<T extends Object> {
  /// [binary] optionally encodes standalone model values. Nested models and
  /// JSON documents still use [toJson] and [fromJson]. Treat input as read-only.
  const NazoAdapter({
    required Map<String, dynamic> Function(T) toJson,
    required T Function(Map<String, dynamic>) fromJson,
    _Binary<T>? binary,
    _Generated<T>? generated,
  }) : _generated = generated,
       _binary = binary,
       _toJson = toJson,
       _fromJson = fromJson;

  final Map<String, dynamic> Function(T) _toJson;
  final T Function(Map<String, dynamic>) _fromJson;

  final _Binary<T>? _binary;
  final _Generated<T>? _generated;
  Type? get _viewType => _generated?.viewType;
  Object _view(Uint8List bytes) => _generated!.view(bytes);
  bool get _hasBinary => _binary != null || _generated != null;

  Uint8List _write(Object value, bool borrow) {
    if (_generated != null) {
      return ModelWriter.encode(value as T, _generated.write, borrow: borrow);
    }
    final bytes = _binary!.encode(value as T);
    return borrow ? bytes : Uint8List.fromList(bytes);
  }

  void _put(ModelWriter w, Object value) =>
      w.record(value as T, _generated!.write);

  T _read(Uint8List bytes) =>
      _generated == null ? _binary!.decode(bytes) : _generated.read(bytes);

  Type get _type => T;
  Type get _listType => List<T>;
  Object _encode(Object value) => _toJson(value as T);
  T _decode(Object? json) => _fromJson(json as Map<String, dynamic>);
  List<T> _decodeList(List values) =>
      List<T>.generate(values.length, (i) => _decode(values[i]));
}

Uint8List keyBytes(Object key) => switch (key) {
  Uint8List bytes => bytes,
  String text => _stringKey(text),
  _ => throw ArgumentError.value(key, 'key', 'Expected String or Uint8List'),
};

// ASCII already has the required UTF-8 representation. Stop at the first
// non-ASCII code unit and let the SDK handle the entire Unicode string.
bool writeAscii(String value, Uint8List bytes, int start) {
  for (var i = 0; i < value.length; i++) {
    final c = value.codeUnitAt(i);
    if (c > 127) return false;
    bytes[start + i] = c;
  }
  return true;
}

Uint8List _stringKey(String text) {
  final bytes = Uint8List(text.length);
  return writeAscii(text, bytes, 0) ? bytes : utf8.encode(text);
}

// Dynamic reads expose the same bytes as the native API. There is no type tag
// in the store: a decimal integer is also a valid input to native increment.
bool rawBytes<T>() => T == Uint8List || T == dynamic || T == Object;

// Only dart2js represents integers as JS numbers. A rounded integer must
// never become a transaction's replacement value.
int exactInt(int n) {
  if (identical(1, 1.0) && (n < -9007199254740991 || n > 9007199254740991)) {
    throw RangeError.value(
      n,
      'value',
      'Use a String for integers outside the safe JS range',
    );
  }
  return n;
}

// Let the VM parse JSON from UTF-8 without constructing an intermediate String.
final jsonBytes = utf8.decoder.fuse(json.decoder);

String decodeString(Uint8List bytes, int start, int end) {
  final text = utf8.decoder.convert(bytes, start, end);
  // The UTF-8 decoder consumes an initial BOM, but a KV string retains it.
  return (end - start >= 3 &&
          bytes[start] == 0xef &&
          bytes[start + 1] == 0xbb &&
          bytes[start + 2] == 0xbf
      ? '\ufeff$text'
      : text);
}

final class ValueCodec {
  final Map<Type, NazoAdapter> _adapters;
  bool _hasBinary = false;
  final Map<Type, Object Function(Uint8List)> _views;
  bool get hasModels => _views.isNotEmpty;

  ValueCodec(List<NazoAdapter> adapters)
    : _adapters = adapters.isEmpty ? const {} : {},
      _views = adapters.isEmpty ? const {} : {} {
    for (final adapter in adapters) {
      if (_adapters.containsKey(adapter._type) ||
          _views.containsKey(adapter._type)) {
        throw ArgumentError('Duplicate adapter for ${adapter._type}');
      }
      _hasBinary |= adapter._hasBinary;
      if (adapter._viewType case final type?) {
        if (_adapters.containsKey(type) || _views.containsKey(type)) {
          throw ArgumentError('Duplicate adapter for $type');
        }
        _views[type] = adapter._view;
      }
      _adapters[adapter._type] = adapter;
      _adapters[adapter._listType] = adapter;
    }
  }

  // Skip the extra lookup for JSON-only stores. List<T> shares the same
  // adapter as T, but only standalone models use its binary representation.
  NazoAdapter? _binaryAdapter(Type type) {
    final adapter = _adapters[type];
    return adapter != null && adapter._hasBinary && adapter._type == type
        ? adapter
        : null;
  }

  void writeValue(ModelWriter w, Object value) {
    if (value is Uint8List) return w.blob(value);
    final adapter = _binaryAdapter(value.runtimeType);
    if (adapter != null && adapter._viewType != null) {
      adapter._put(w, value);
    } else {
      w.blob(encode(value, borrow: true));
    }
  }

  Uint8List encode(Object value, {bool borrow = false}) {
    if (value is Uint8List) return value;
    if (value is String) return utf8.encode(value);
    if (identical(1, 1.0) && value is int) exactInt(value);
    if (value is num) return utf8.encode(value.toString());
    if (value is bool) return Uint8List(1)..[0] = value ? 1 : 0;
    if (value is DateTime) return utf8.encode(value.toIso8601String());
    if (_hasBinary) {
      final adapter = _binaryAdapter(value.runtimeType);
      if (adapter != null) return adapter._write(value, borrow);
    }
    return encodeJson(value);
  }

  late final _encoder = JsonUtf8Encoder(null, _toJson);

  Uint8List encodeJson(Object? value) {
    final bytes = _encoder.convert(value);
    return bytes is Uint8List ? bytes : Uint8List.fromList(bytes);
  }

  Object? _toJson(dynamic value) {
    final adapter = _adapters[value.runtimeType];
    return adapter == null ? value.toJson() : adapter._encode(value);
  }

  T decode<T>(Uint8List bytes) {
    if (rawBytes<T>()) return bytes as T;
    if (T == bool) {
      if (bytes.length != 1 || bytes[0] > 1) {
        throw const FormatException('Invalid boolean');
      }
      return (bytes[0] == 1) as T;
    }
    if (T == String) return decodeString(bytes, 0, bytes.length) as T;
    if (T == int)
      return exactInt(int.parse(utf8.decode(bytes), radix: 10)) as T;
    if (T == double) return double.parse(utf8.decode(bytes)) as T;
    if (T == num) return num.parse(utf8.decode(bytes)) as T;
    if (T == DateTime) return DateTime.parse(utf8.decode(bytes)) as T;
    if (_hasBinary) {
      final adapter = _binaryAdapter(T);
      if (adapter != null) return adapter._read(bytes) as T;
      final view = _views[T];
      if (view != null) return view(bytes) as T;
    }
    return fromJson<T>(jsonBytes.convert(bytes));
  }

  T fromJson<T>(Object? json) {
    if (json is T) return json;
    final adapter = _adapters[T];
    if (adapter != null) {
      return (json is List ? adapter._decodeList(json) : adapter._decode(json))
          as T;
    }
    if (json is List) {
      if (T == List<String>) return List<String>.from(json) as T;
      if (T == List<int>) return List<int>.from(json) as T;
      if (T == List<double>)
        return [for (final n in json) (n as num).toDouble()] as T;
      if (T == List<num>) return List<num>.from(json) as T;
      if (T == List<bool>) return List<bool>.from(json) as T;
      if (T == List<Map<String, dynamic>>)
        return List<Map<String, dynamic>>.from(json) as T;
    }
    if (json is Map) {
      if (T == Map<String, String>) return Map<String, String>.from(json) as T;
      if (T == Map<String, int>) return Map<String, int>.from(json) as T;
      if (T == Map<String, double>)
        return <String, double>{
              for (final entry in json.entries)
                entry.key as String: (entry.value as num).toDouble(),
            }
            as T;
      if (T == Map<String, num>) return Map<String, num>.from(json) as T;
      if (T == Map<String, bool>) return Map<String, bool>.from(json) as T;
    }
    throw UnsupportedError(
      'Cannot decode ${json.runtimeType} as $T. Check the requested type or register a NazoAdapter.',
    );
  }
}
