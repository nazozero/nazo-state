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
dart run nazo_state_generator
```

The default entry is `lib/models.dart`. To choose another library, pass its
path to the command. Import the generated file and use its database entry
point. The generator resolves annotated classes declared or exported by the
entry library and follows annotated field types across imports.

```dart
import 'models.dart';
import 'models.nazo.dart';

Future<void> main() async {
  final db = await Nazo.open();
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

## Storage format

Standalone model values use generated binary code in ordinary KV operations,
batches, transactions, hash fields, Watch and Pub/Sub. Fields are written in
constructor parameter order. Nested models share the same writer. Strings use
UTF-8, byte arrays use raw bytes and dates store microseconds and the UTC flag.
Nullable fields, lists and string-keyed maps are supported. Use `dynamic`
only for plain JSON values. Recursive types can represent trees.

The bytes contain no field names or schema version. Changing parameter order,
type or nullability changes the layout. Keep the same schema when reopening.
Plan a migration before changing a stored model. Previously stored JSON values
are not detected automatically. Explicit JSON documents and top-level lists
continue to use the JSON mappings, including ISO dates and base64 byte arrays.

## Reading selected fields

```dart
final view = await db.get<UserView>('user:1');
print(view?.name);
```

The generator also emits a read-only view per model. Use it for standalone
binary values in typed reads, transactions, Watch and Pub/Sub. Each field is
decoded once on first access. Locating a later field skips earlier bytes and
walks variable-length collections without building them. Selecting a nested
field decodes that field as a whole. The view keeps the entire record alive
and validates only the data it visits. Use the original type for writes,
full validation, lists and JSON documents.

## Multiple libraries

Export independent models from a single entry file. A model referenced by
another model's fields is already included. Run the generator once for the
entry file. Regenerate after upgrading. Use `Nazo.open()` for the default
database or `Nazo.open(name: 'chat', options: options)` for a separate store.
Options are now named. Both handles register in the calling isolate for
controllers with `NazoScope`. Await `close()` before reusing a name or path.
For unregistered handles use `NazoState.open(options, nazoAdapters)`.
The generated `nazoAdapters` constant is also available for explicit wiring.
Register each type only once.

For an existing JSON codec, register its functions directly.

```dart
final adapter = NazoAdapter<User>(
  toJson: (user) => user.toJson(),
  fromJson: User.fromJson,
);
```
