/// Field operations used by nazo_state_generator. The model constructor
/// defines field order and types, so values carry no field names or type IDs.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'src/adapter.dart' show exactInt, jsonBytes, decodeString, writeAscii;

final class ModelWriter {
  // One bounded scratch buffer per isolate. Take it out of the slot before
  // invoking model code so a reentrant encode cannot overwrite this record.
  static ByteData? _spare;
  ByteData _data;
  int _offset = 0;

  ByteData Function(int, int)? _grow;
  ModelWriter._(this._data, [this._grow]);

  /// Write synchronously into a caller-owned request. A retained writer
  /// must have no access to the frame after the callback returns.
  static int writeTo(
    ByteData initial,
    ByteData Function(int, int) grow,
    void Function(ModelWriter) write,
  ) {
    final writer = ModelWriter._(initial, grow);
    try {
      write(writer);
      return writer._offset;
    } finally {
      writer._data = ByteData(0);
      writer._grow = null;
    }
  }

  void record<T>(T value, void Function(ModelWriter, T) write) {
    final start = _reserve(4);
    write(this, value);
    _data.setUint32(start, _offset - start - 4, Endian.little);
  }

  /// Borrowed until the next encode. Consume or snapshot synchronously.
  static Uint8List encode<T>(T value, void Function(ModelWriter, T) write) {
    final writer = ModelWriter._(_spare ?? ByteData(512));
    _spare = null;
    write(writer, value);
    final data = writer._data;
    if (data.lengthInBytes <= 4096) _spare = data;
    return data.buffer.asUint8List(0, writer._offset);
  }

  int _reserve(int count) {
    final start = _offset;
    _offset += count;
    if (_offset > _data.lengthInBytes) {
      if (_grow case final grow?) {
        _data = grow(_offset, start);
        return start;
      }
      final next = Uint8List(_offset + start);
      next.setRange(0, start, _data.buffer.asUint8List());
      _data = ByteData.sublistView(next);
    }
    return start;
  }

  void flag(bool value) {
    final i = _reserve(1);
    _data.setUint8(i, value ? 1 : 0);
  }

  void _length(int n) {
    final i = _reserve(4);
    _data.setUint32(i, n, Endian.little);
  }

  void integer(int value) {
    final i = _reserve(8);
    if (identical(1, 1.0)) {
      // JavaScript ByteData lacks setInt64. Split safe integers into words.
      exactInt(value);
      _data.setUint32(i, value, Endian.little);
      _data.setInt32(i + 4, (value / 0x100000000).floor(), Endian.little);
    } else {
      _data.setInt64(i, value, Endian.little);
    }
  }

  void floating(double value) {
    final i = _reserve(8);
    _data.setFloat64(i, value, Endian.little);
  }

  void number(num value) {
    // JavaScript also reports -0.0 as an int. Preserve its sign bit.
    if (value is int && !(value == 0 && value.isNegative)) {
      flag(true);
      integer(value);
    } else {
      flag(false);
      floating(value.toDouble());
    }
  }

  void date(DateTime value) {
    integer(value.microsecondsSinceEpoch);
    flag(value.isUtc);
  }

  void blob(Uint8List value) {
    _length(value.length);
    final start = _reserve(value.length);
    _data.buffer.asUint8List().setRange(start, _offset, value);
  }

  void text(String value) {
    final start = _reserve(4 + value.length);
    if (writeAscii(value, _data.buffer.asUint8List(), start + 4)) {
      _data.setUint32(start, value.length, Endian.little);
    } else {
      _offset = start;
      blob(utf8.encode(value));
    }
  }

  void dynamicValue(dynamic value) => text(jsonEncode(value));

  void optional<T>(T? value, void Function(T) write) {
    flag(value != null);
    if (value != null) write(value);
  }

  void list<T>(List<T> values, void Function(T) write) {
    _length(values.length);
    for (final value in values) {
      write(value);
    }
  }

  void map<T>(Map<String, T> values, void Function(T) write) {
    _length(values.length);
    values.forEach((key, value) {
      text(key);
      write(value);
    });
  }
}

final class ModelReader {
  ModelReader(this._bytes, [this._offset = 0])
    : _data = ByteData.sublistView(_bytes);
  final Uint8List _bytes;
  final ByteData _data;
  int _offset;

  int get position => _offset;
  void skip(int count) {
    _offset += count;
    if (_offset > _bytes.length) throw const FormatException('Truncated model');
  }

  void skipBytes() => skip(_length());
  void skipItems(void Function() item, {bool keys = false}) {
    for (var n = _length(); n > 0; n--) {
      if (keys) skipBytes();
      item();
    }
  }

  T finish<T>(T value) {
    if (_offset != _bytes.length)
      throw const FormatException('Trailing model bytes');
    return value;
  }

  bool flag() => switch (_bytes[_offset++]) {
    0 => false,
    1 => true,
    _ => throw const FormatException('Invalid model flag'),
  };

  int _length() {
    final n = _data.getUint32(_offset, Endian.little);
    _offset += 4;
    return n;
  }

  int integer() {
    final i = _offset;
    _offset += 8;
    if (identical(1, 1.0)) {
      return exactInt(
        _data.getInt32(i + 4, Endian.little) * 0x100000000 +
            _data.getUint32(i, Endian.little),
      );
    }
    return _data.getInt64(i, Endian.little);
  }

  double floating() {
    final result = _data.getFloat64(_offset, Endian.little);
    _offset += 8;
    return result;
  }

  num number() => flag() ? integer() : floating();
  DateTime date() =>
      DateTime.fromMicrosecondsSinceEpoch(integer(), isUtc: flag());

  Uint8List _view() {
    final n = _length();
    return Uint8List.sublistView(_bytes, _offset, _offset += n);
  }

  Uint8List blob() => Uint8List.fromList(_view());
  String text() {
    final n = _length();
    final i = _offset;
    _offset += n;
    return decodeString(_bytes, i, _offset);
  }

  dynamic dynamicValue() => jsonBytes.convert(_view());
  T? optional<T>(T Function() read) => flag() ? read() : null;

  List<T> list<T>(T Function() read) => [
    for (var n = _length(); n > 0; n--) read(),
  ];
  Map<String, T> map<T>(T Function() read) => {
    for (var n = _length(); n > 0; n--) text(): read(),
  };
}
