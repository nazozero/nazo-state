//! Dispatch through the native identity already found for the complete name.
//!
//! The parser reconstructs one tuple match. Literal and OR patterns select
//! constant native IDs; identifier guards still receive the complete original
//! name. Each original cfg attribute, guard and body stays on the same arm.
//! No body is duplicated, no name is compared again inside a literal arm, and
//! no closure or loop is introduced around return/?/break/continue.
//!
//! This internal macro accepts literal/OR patterns, identifier guards, a final
//! wildcard, and `#[cfg(...)]` attributes. Other pattern forms and attributes
//! are deliberately unsupported. Expansion remains subject to the compiler's
//! macro recursion limit; there is no separate fixed arm-count table.

// A scalar pattern/expression for dispatchers that do not need a normalized
// name. Literal still rejects an unknown command at compile time.
macro_rules! native_id {
    ($name:literal) => {
        $crate::commands::metadata::Literal::<
            { $crate::commands::metadata::native_literal($name).value() },
        >::VALUE
    };
}

pub(crate) use native_id;

macro_rules! with_id {
    // A macro can expand to a pattern, but cannot emit a list of match arms.
    // Accumulate complete arms before emitting the single tuple match.
    (@parse [$id:ident $name:ident] [] [$($arms:tt)*];
    ) => {{
        match ($id, $name) {
            $($arms)*
        }
    }};

    // Appending a comma at entry lets expression arms omit their final comma.
    (@parse $operands:tt $attributes:tt $arms:tt; , $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_id::with_id!(
            @parse $operands $attributes $arms; $($remaining)*
        )
    };

    (@parse $operands:tt [$($attributes:tt)*] $arms:tt;
        #[cfg($condition:meta)] $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_id::with_id!(
            @parse $operands [$($attributes)* #[cfg($condition)]] $arms;
            $($remaining)*
        )
    };

    // Keep the combined OR and its guard on one arm: duplicate alternatives
    // may cause a false guard to be evaluated more than once in ordinary Rust.
    (@parse $operands:tt [$($attributes:tt)*] [$($arms:tt)*];
        $first:tt $(| $alternative:tt)* $(if $guard:expr)? =>
        $body:expr, $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_id::with_id!(
            @parse $operands []
            [$($arms)*
                $($attributes)*
                $crate::commands::dispatch_id::with_id!(
                    @pattern [$first $(| $alternative)*]
                ) $(if $guard)? => $body,
            ]; $($remaining)*
        )
    };
    (@parse $operands:tt [$($attributes:tt)*] [$($arms:tt)*];
        $first:tt $(| $alternative:tt)* $(if $guard:expr)? =>
        $body:block $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_id::with_id!(
            @parse $operands []
            [$($arms)*
                $($attributes)*
                $crate::commands::dispatch_id::with_id!(
                    @pattern [$first $(| $alternative)*]
                ) $(if $guard)? => $body,
            ]; $($remaining)*
        )
    };
    (@parse $operands:tt $attributes:tt $arms:tt; $($remaining:tt)*
    ) => {
        compile_error!("with_id! expects literal/OR, identifier, or wildcard arms with optional guards and cfg attributes")
    };

    (@pattern [$first:literal $(| $alternative:literal)*]) => {
        ($crate::commands::metadata::Literal::<{
            $crate::commands::metadata::native_literal($first).value()
        }>::VALUE, _)
        $(| ($crate::commands::metadata::Literal::<{
            $crate::commands::metadata::native_literal($alternative).value()
        }>::VALUE, _))*
    };
    (@pattern [$binding:ident]) => { (_, $binding) };
    (@pattern [_]) => { (_, _) };
    (@pattern [$($pattern:tt)*]) => {
        compile_error!("with_id! expects literal/OR, identifier, or wildcard patterns")
    };

    ($id:expr, $name:expr, { $($arms:tt)* }) => {{
        let __id: u16 = $id;
        let __name: &[u8] = $name;
        $crate::commands::dispatch_id::with_id!(
            @parse [__id __name] [] []; $($arms)* ,
        )
    }};
}

pub(crate) use with_id;

#[cfg(test)]
mod tests {
    use crate::commands::metadata::native_literal;
    use std::{any::TypeId, cell::Cell};

    fn type_id<T: 'static>(_: T) -> TypeId {
        TypeId::of::<T>()
    }

    #[test]
    fn alternatives_share_one_body() {
        fn selected(name: &[u8]) -> TypeId {
            with_id!(native_literal(name).value(), name, {
                b"GET" | b"SET" | b"MGET" => type_id(|| ()),
                _ => panic!("unexpected name"),
            })
        }
        // Duplicating this body would create a distinct closure type per arm,
        // even when every selected body still happened to execute only once.
        assert_eq!(selected(b"GET"), selected(b"SET"));
        assert_eq!(selected(b"GET"), selected(b"MGET"));
    }

    #[test]
    #[allow(unreachable_patterns)]
    fn guard_fallthrough_and_cfg_match_ordinary_rust() {
        let baseline_guards = Cell::new(0);
        let baseline = match b"GET".as_slice() {
            b"GET" | b"GET" | b"SET"
                if {
                    baseline_guards.set(baseline_guards.get() + 1);
                    false
                } =>
            {
                panic!("false guard entered its body")
            }
            #[cfg(any())]
            b"GET" if disabled_guard_must_not_resolve() => disabled_body_must_not_resolve(),
            #[cfg(test)]
            b"GET"
                if {
                    baseline_guards.set(baseline_guards.get() + 1);
                    true
                } =>
            {
                7
            }
            _ => 0,
        };
        let guards = Cell::new(0);
        let selected = with_id!(native_literal(b"GET").value(), b"GET", {
            b"GET" | b"GET" | b"SET" if {
                guards.set(guards.get() + 1);
                false
            } => panic!("false guard entered its body"),
            #[cfg(any())]
            b"UNKNOWN_DISABLED_LITERAL" if disabled_guard_must_not_resolve() =>
                disabled_body_must_not_resolve(),
            #[cfg(test)]
            b"GET" if {
                guards.set(guards.get() + 1);
                true
            } => 7,
            _ => 0
        });
        assert_eq!(selected, baseline);
        assert_eq!(guards.get(), baseline_guards.get());
        assert_eq!(guards.get(), 3);
    }

    #[test]
    fn prefix_bindings_and_unknown_keep_complete_names() {
        let prefix = b"outer binding";
        let result = with_id!(native_literal(b"FT.SUGADD").value(), b"FT.SUGADD", {
            prefix if prefix.starts_with(b"FT.") => {
                assert_eq!(prefix, b"FT.SUGADD");
                prefix.len()
            }
            _ => 0,
        });
        assert_eq!(result, 9);
        assert_eq!(prefix, b"outer binding");
        let guard_only = with_id!(native_literal(b"TIMESERIES.MGET").value(), b"TIMESERIES.MGET", {
            name if name.starts_with(b"TIMESERIES.") => 7,
            _ => 0,
        });
        assert_eq!(guard_only, 7);
        let unknown = with_id!(native_literal(b"UNKNOWN").value(), b"UNKNOWN", {
            b"GET" | b"SET" => false,
            name => name == b"UNKNOWN",
        });
        assert!(unknown);
    }

    #[test]
    fn both_operands_are_evaluated_once() {
        let ids = Cell::new(0);
        let names = Cell::new(0);
        let result = with_id!(
            {
                ids.set(ids.get() + 1);
                native_literal(b"GET").value()
            },
            {
                names.set(names.get() + 1);
                b"GET"
            },
            {
                b"GET" => 3,
                _ => 0,
            }
        );
        assert_eq!((result, ids.get(), names.get()), (3, 1, 1));
    }

    #[test]
    fn return_question_mark_and_fn_once_keep_their_original_scope() {
        fn run(name: &[u8], payload: String) -> Result<usize, &'static str> {
            let emit = move || payload.into_bytes().len();
            let length = with_id!(native_literal(name).value(), name, {
                b"GET" | b"MGET" => return Ok(emit()),
                b"SET" => Err::<usize, _>("original function error")?,
                _ => 0,
            });
            Ok(length)
        }
        assert_eq!(run(b"GET", "value".into()), Ok(5));
        assert_eq!(run(b"MGET", "values".into()), Ok(6));
        assert_eq!(run(b"SET", "unused".into()), Err("original function error"));
        assert_eq!(run(b"UNKNOWN", "unused".into()), Ok(0));
    }

    #[test]
    fn break_and_continue_still_target_the_surrounding_loop() {
        let mut count = 0;
        for name in [b"GET".as_slice(), b"MGET", b"SET", b"UNKNOWN"] {
            with_id!(native_literal(name).value(), name, {
                b"GET" => continue,
                b"SET" => break,
                _ => count += 1,
            });
        }
        assert_eq!(count, 1);
    }
}
