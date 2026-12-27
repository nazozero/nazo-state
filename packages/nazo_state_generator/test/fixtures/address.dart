import 'package:nazo_state/nazo_state.dart';

@NazoModel()
final class Address {
  const Address.at(this.street, [this.floor]);

  final String street;
  final int? floor;
}
