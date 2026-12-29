use super::{Schema, order};
use crate::{ByteStore, native::NativeBackend};

pub(super) fn install(store: &ByteStore, schema: &Schema) {
    let image = serde_json::to_vec(&(
        vec![(&schema.identity, schema)],
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new(),
        1u64,
    ))
    .unwrap();
    store
        .native_search_scope(|read| {
            Ok((
                order::catalog_changes(read, Some(&image), Default::default())?,
                (),
            ))
        })
        .unwrap();
}
