use super::{Schema, order};
use crate::{ByteStore, native::NativeBackend};

pub(super) fn single_index_catalog(name: &[u8], schema: &Schema, epoch: u64) -> Vec<u8> {
    serde_json::to_vec(&(
        [(name, schema)],
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new(),
        epoch,
    ))
    .unwrap()
}

pub(super) fn install(store: &ByteStore, schema: &Schema) {
    let image = single_index_catalog(&schema.identity, schema, 1);
    store
        .native_search_scope(|read| {
            Ok((
                order::catalog_changes(read, Some(&image), Default::default())?,
                (),
            ))
        })
        .unwrap();
}
