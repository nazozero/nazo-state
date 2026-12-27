# NazoState adapter generator

Add `nazo_state` to your dependencies and `nazo_state_generator` to your
dev dependencies. The generator requires Dart 3.13 or later. Generated code
imports the runtime, your model libraries and any required SDK codecs.

Mark the data classes in `lib/models.dart`.

```dart
import 'package:nazo_state/nazo_state.dart';

@NazoModel()
final class User {
  const User(this.id, {required this.name});
  final int id;
  final String name;
}
```

Run this command from the application root whenever the models change.

```sh
dart run nazo_state_generator lib/models.dart
```

Import the generated file next to your models and register its adapters when
opening the database.

```dart
import 'package:nazo_state/nazo_state.dart';
import 'models.dart';
import 'models.nazo.dart';

Future<void> main() async {
  final db = await NazoState.open(const NazoOptions(adapters: nazoAdapters));
  try {
    await db.set('user:1', const User(1, name: 'Ada'));
    final user = await db.get<User>('user:1');
    print(user?.name);
  } finally {
    await db.close();
  }
}
```

Use public, concrete classes without type parameters, a custom superclass
or mixins. The generator selects the primary constructor, the unnamed
constructor or a single public named constructor. Each stored instance field
must match a constructor parameter by name and type. Static fields and
computed getters are ignored.

Supported fields include strings, booleans, numbers, `DateTime` (ISO 8601),
`Uint8List` (base64), nested annotated classes, lists and string-keyed maps.
Nullable fields and elements are supported. Use `dynamic` only for plain JSON
values. Recursive types can represent trees. JSON cannot represent cyclic
object graphs.

Each generated list registers only the models declared in its input library.
Nested models imported from other libraries work automatically. To also store
an imported `Address` directly, run the generator for `lib/address.dart`
and combine both lists.

```dart
import 'package:nazo_state/nazo_state.dart';
import 'address.nazo.dart' as address;
import 'models.nazo.dart' as models;

const options = NazoOptions(
  adapters: [...models.nazoAdapters, ...address.nazoAdapters],
);
```

For an existing JSON codec, register its functions directly.

```dart
final adapter = NazoAdapter<User>(
  toJson: (user) => user.toJson(),
  fromJson: User.fromJson,
);
```
