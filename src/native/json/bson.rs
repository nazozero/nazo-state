//! BSON is an input format only. Validate bounded slices before the upstream
//! pure-Rust decoder constructs the document, then follow RedisJSON's first-field rule.
use super::{MAX_JSON_BYTES, Value, invalid, json_error};
use ::bson::{Document, RawBsonRef, RawDocument};
use std::io;

pub(super) fn json(input: &[u8]) -> io::Result<Vec<u8>> {
    let header: [u8; 4] = input
        .get(..4)
        .ok_or_else(|| json_error("failed to fill whole buffer"))?
        .try_into()
        .unwrap();
    let length = i32::from_le_bytes(header);
    if length < 5 {
        return Err(json_error("document size too small"));
    }
    // The reference accepts bytes after the first BSON document. An incomplete
    // document still reaches the same RawDocument validation without reserving
    // memory based on an untrusted declared length.
    let raw =
        RawDocument::from_bytes(&input[..input.len().min(length as usize)]).map_err(json_error)?;
    if raw.as_bytes().len() > MAX_JSON_BYTES {
        return Err(invalid("ERR JSON document exceeds limit"));
    }
    validate(raw, 0)?;
    let document: Document = ::bson::from_slice(raw.as_bytes()).map_err(json_error)?;
    let document: Document = ::bson::from_document(document).map_err(json_error)?;
    let value: Value = document
        .into_iter()
        .next()
        .map_or(Value::Null, |(_, value)| value.into());
    super::to_bytes(&value)
}

fn validate(document: &RawDocument, depth: usize) -> io::Result<()> {
    if depth > 128 {
        return Err(invalid("ERR recursion limit exceeded"));
    }
    for field in document {
        validate_value(field.map_err(json_error)?.1, depth + 1)?;
    }
    Ok(())
}

fn validate_value(value: RawBsonRef<'_>, depth: usize) -> io::Result<()> {
    if depth > 128 {
        return Err(invalid("ERR recursion limit exceeded"));
    }
    match value {
        RawBsonRef::Document(child) => validate(child, depth)?,
        RawBsonRef::Array(child) => {
            for value in child {
                validate_value(value.map_err(json_error)?, depth + 1)?;
            }
        }
        RawBsonRef::JavaScriptCodeWithScope(child) => validate(child.scope, depth)?,
        _ => {}
    }
    Ok(())
}
