use omnilua::{FromLua, Function, Lua, LuaError, LuaString, LuaVersion, Value, Variadic};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const BINARY: &[u8] = b"nul\0\xfftail";
const LONG: &[u8] =
    b"a-long-constant-with-distinct-payload-0123456789-abcdefghijklmnopqrstuvwxyz-END";
const READER_FAILURE: &str = "undump contract reader stopped deliberately";
const PROGRAM: &str = r#"
local empty = ''
local short = 'short-token'
local binary = 'nul\000\255tail'
local long = 'a-long-constant-with-distinct-payload-0123456789-abcdefghijklmnopqrstuvwxyz-END'
local negative_zero = -0.0
local function nested()
    if short ~= 'short-token' then error('repeated string changed') end
    return empty, short, binary, long, 1 / negative_zero, probe
end
return nested
"#;

#[derive(Clone, Copy, Debug)]
enum Ending {
    Error,
    Nil,
    Empty,
}

struct Streamed {
    function: Option<Function>,
    error: Option<String>,
    calls: Vec<usize>,
}

fn encode(version: LuaVersion, source: &[u8]) -> Vec<u8> {
    Lua::new_versioned(version)
        .load(source)
        .set_name("=undump_contract")
        .into_function()
        .unwrap()
        .dump(false)
        .unwrap()
}

fn stream(lua: &Lua, chunks: Vec<Vec<u8>>, ending: Ending) -> Streamed {
    let next = Cell::new(0);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let observed = calls.clone();
    let reader = lua
        .create_function(move |lua, (): ()| -> omnilua::Result<Option<LuaString>> {
            let index = next.get();
            next.set(index + 1);
            observed.borrow_mut().push(index);
            lua.globals()
                .raw_set("reader_step", i64::try_from(index).unwrap())?;
            // A real reentrant reader may request collection while the
            // decoder is still assembling its unrooted prototype graph.
            lua.gc_collect();
            match chunks.get(index) {
                Some(bytes) => lua.create_string(bytes).map(Some),
                None => match ending {
                    Ending::Error => {
                        Err(LuaError::runtime(format_args!("{READER_FAILURE}")).into())
                    }
                    Ending::Nil => Ok(None),
                    Ending::Empty => lua.create_string(b"").map(Some),
                },
            }
        })
        .unwrap();
    let load: Function = lua.globals().raw_get("load").unwrap();
    let (function, error): (Option<Function>, Option<LuaString>) =
        load.call((reader, "=undump_contract", "b")).unwrap();
    let calls = calls.borrow().clone();
    Streamed {
        function,
        error: error.map(|value| value.to_str().unwrap()),
        calls,
    }
}

fn check_function(lua: &Lua, function: Function, expected_probe: i64) {
    let nested: Function = function.call(()).unwrap();
    let returned: Variadic<Value> = nested.call(()).unwrap();
    let [empty, short, binary, long, reciprocal, probe]: [Value; 6] =
        returned.into_vec().try_into().unwrap();
    let empty = LuaString::from_lua(empty, lua).unwrap();
    let short = LuaString::from_lua(short, lua).unwrap();
    let binary = LuaString::from_lua(binary, lua).unwrap();
    let long = LuaString::from_lua(long, lua).unwrap();
    let reciprocal = f64::from_lua(reciprocal, lua).unwrap();
    let probe = i64::from_lua(probe, lua).unwrap();
    assert!(empty.as_bytes().unwrap().is_empty());
    assert_eq!(short.as_bytes().unwrap().as_slice(), b"short-token");
    assert_eq!(binary.as_bytes().unwrap().as_slice(), BINARY);
    assert_eq!(long.as_bytes().unwrap().as_slice(), LONG);
    assert!(reciprocal.is_infinite() && reciprocal.is_sign_negative());
    assert_eq!(probe, expected_probe);
}

fn position(bytes: &[u8], marker: &[u8]) -> usize {
    let found = bytes
        .windows(marker.len())
        .enumerate()
        .filter(|(_, bytes)| *bytes == marker)
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    assert_eq!(found.len(), 1, "fixture marker must occur once in the dump");
    found[0]
}

fn split(bytes: &[u8], cuts: &[usize]) -> Vec<Vec<u8>> {
    let mut start = 0;
    cuts.iter()
        .copied()
        .chain(std::iter::once(bytes.len()))
        .map(|end| {
            assert!(start < end && end <= bytes.len());
            let chunk = bytes[start..end].to_vec();
            start = end;
            chunk
        })
        .collect()
}

#[test]
fn complete_and_streamed_binary_strings_keep_values_and_reader_order() {
    for version in [LuaVersion::V51, LuaVersion::V55] {
        let encoded = encode(version, PROGRAM.as_bytes());
        let binary = position(&encoded, BINARY);
        let long = position(&encoded, LONG);
        let lua = Lua::new_versioned(version);
        lua.globals().raw_set("probe", 11).unwrap();
        let function = lua.load(&encoded).into_function().unwrap();
        lua.gc_collect();
        check_function(&lua, function, 11);

        // The cuts are located from actual literal payload bytes, not by a
        // second implementation of the binary format or the ZIO cursor.
        let layouts = [
            vec![encoded.clone()],
            split(&encoded, &[binary]),
            split(&encoded, &[binary + 3]),
            split(&encoded, &[binary + BINARY.len()]),
            split(&encoded, &[long, long + 1, long + LONG.len()]),
            encoded.chunks(1).map(<[u8]>::to_vec).collect(),
        ];
        for (index, chunks) in layouts.into_iter().enumerate() {
            let supplied = chunks.len();
            let lua = Lua::new_versioned(version);
            let probe = 97 + i64::try_from(index).unwrap();
            lua.globals().raw_set("probe", probe).unwrap();
            let loaded = stream(&lua, chunks, Ending::Error);
            assert!(loaded.error.is_none(), "{:?}", loaded.error);
            assert_eq!(loaded.calls, (0..supplied).collect::<Vec<_>>());
            let step: i64 = lua.globals().raw_get("reader_step").unwrap();
            assert_eq!(step, i64::try_from(supplied - 1).unwrap());
            let function = loaded.function.expect("complete binary load");
            lua.gc_collect();
            check_function(&lua, function, probe);
            // A poison reader call after the complete encoded program must
            // never occur just to check EOF or pre-flatten the whole input.
            lua.gc_collect();
            assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42);
        }
    }
}

#[test]
fn truncated_binary_readers_preserve_their_error_and_stop_at_the_required_prefix() {
    for version in [LuaVersion::V51, LuaVersion::V55] {
        let encoded = encode(version, PROGRAM.as_bytes());
        let binary = position(&encoded, BINARY);
        let long = position(&encoded, LONG);
        for cut in [
            1,
            binary,
            binary + 2,
            long + LONG.len() - 1,
            encoded.len() - 1,
        ] {
            let lua = Lua::new_versioned(version);
            let error = match lua.load(&encoded[..cut]).into_function() {
                Ok(_) => panic!("truncated bytecode unexpectedly loaded"),
                Err(error) => error,
            };
            assert!(error.message_lossy().contains("truncated chunk"));
            drop(error);
            assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42);

            for ending in [Ending::Error, Ending::Nil, Ending::Empty] {
                let lua = Lua::new_versioned(version);
                let loaded = stream(&lua, vec![encoded[..cut].to_vec()], ending);
                assert!(loaded.function.is_none());
                assert_eq!(loaded.calls, [0, 1]);
                let step: i64 = lua.globals().raw_get("reader_step").unwrap();
                assert_eq!(step, 1);
                let message = loaded.error.expect("failed load must retain an error");
                match ending {
                    Ending::Error => {
                        assert!(message.contains(READER_FAILURE), "{message}");
                        assert!(!message.contains("truncated chunk"), "{message}");
                    }
                    Ending::Nil | Ending::Empty => {
                        assert!(message.contains("truncated chunk"), "{message}");
                    }
                }
                lua.gc_collect();
                assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42);
            }
        }
    }
}

#[test]
fn loaded_long_strings_still_charge_the_destination_heap_and_recover() {
    const SMALL: usize = 32 * 1024;
    const LARGE: usize = 128 * 1024;
    const GRAPH_ALLOWANCE: usize = 64 * 1024;
    for version in [LuaVersion::V51, LuaVersion::V55] {
        for payload in [SMALL, LARGE] {
            let source = format!("return '{}'", "q".repeat(payload));
            let encoded = encode(version, source.as_bytes());
            let runtime =
                omnilua::LuaRuntime::with_hooks_versioned(omnilua::HostHooks::default(), version)
                    .unwrap();
            let heap = runtime.state().global().heap.clone();
            let lua = runtime.into_lua();
            let chunk = lua.load(&encoded).set_name("=undump_contract");
            lua.gc_collect();
            // The first input copy is already charged. Permit the existing
            // second full-input reservation, then the same graph allowance
            // for both otherwise-identical long-string programs. The small
            // case proves metadata and a 32 KiB payload fit; the 128 KiB
            // destination payload must still exceed the 64 KiB remainder.
            let limit = heap
                .memory_used()
                .checked_add(encoded.len())
                .and_then(|bytes| bytes.checked_add(GRAPH_ALLOWANCE))
                .unwrap();
            heap.set_memory_limit(Some(limit));
            let function = match lua.with_memory_budget(|| chunk.into_function()) {
                Ok(function) => {
                    assert_eq!(payload, SMALL, "large payload bypassed its heap allowance");
                    assert!(!heap.memory_tripped());
                    Some(function)
                }
                Err(error) => {
                    assert_eq!(payload, LARGE, "small positive control failed: {error:?}");
                    assert!(matches!(error.kind(), LuaError::Memory), "{error:?}");
                    assert!(heap.memory_tripped());
                    None
                }
            };
            heap.set_memory_limit(None);
            lua.gc_collect();
            let function = function.unwrap_or_else(|| lua.load(&encoded).into_function().unwrap());
            let value: LuaString = function.call(()).unwrap();
            let bytes = value.as_bytes().unwrap();
            assert_eq!(bytes.len(), payload);
            assert!(bytes.iter().all(|&byte| byte == b'q'));
            drop((bytes, value, function));
            lua.gc_collect();
            assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42);
        }
    }
}
