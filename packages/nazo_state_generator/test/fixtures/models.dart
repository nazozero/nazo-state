import 'dart:typed_data';

import 'package:nazo_state/nazo_state.dart' as db;

import 'address.dart';

@db.NazoModel()
final class User {
  const User(
    this.id, {
    required this.created,
    required this.places,
    this.photo,
    this.manager,
    this.rating,
  });

  final int id;
  final DateTime created;
  final Map<String, List<Address?>> places;
  final Uint8List? photo;
  final User? manager;
  final double? rating;
  String get label => 'User $id';
  static const category = 'staff';
}

@db.NazoModel()
final class Point(final int x, final int y);

@db.NazoModel()
final class Values {
  const Values(this.enabled, this.items, this.extra, this.data);
  final bool enabled;
  final List<num?> items;
  final dynamic extra;
  final Map<String, Uint8List?> data;
}

@db.NazoModel()
final class Marker {
  const Marker();
}
