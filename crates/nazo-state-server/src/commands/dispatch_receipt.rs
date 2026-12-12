//! Attach a native identity inside the arm selected by the existing dispatch.
//!
//! The parser reconstructs one match, preserving each original pattern, guard,
//! cfg attribute and body. A selected literal arm records its constant identity
//! before entering the body. An OR arm keeps one shared body and, only when a
//! receipt is present, uses a small literal match to select the identity.
//! Prefix and wildcard arms pass their bodies through without recording or
//! rebinding. No body is duplicated or wrapped in a closure or a loop.
//!
//! This internal macro accepts literal/OR patterns, identifier guards, a final
//! wildcard, and `#[cfg(...)]` attributes. Other pattern forms and attributes
//! are deliberately unsupported. Expansion remains subject to the compiler's
//! macro recursion limit; there is no separate fixed arm-count table.
//! The receipt operand must have a known `Option<&Receipt>` type; tests may use
//! a recorder with the same `record_native(NativeIndex)` operation.

macro_rules! with_receipt {
    // Collect complete arms before emitting the one match expression: a macro
    // invocation cannot expand directly into a list of match arms.
    (@parse [$receipt:ident $name:ident] [] [$($arms:tt)*];
    ) => {{
        match $name {
            $($arms)*
        }
    }};

    // Appending a comma at entry lets expression arms omit their final comma.
    (@parse $operands:tt $attributes:tt $arms:tt; , $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse $operands $attributes $arms; $($remaining)*
        )
    };

    // Preserve each attribute on its original complete arm, including its
    // guard and body. No cfg predicate is synthesized for unannotated arms.
    (@parse $operands:tt [$($attributes:tt)*] $arms:tt;
        #[cfg($condition:meta)] $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse $operands [$($attributes)* #[cfg($condition)]] $arms;
            $($remaining)*
        )
    };

    // Keep the original combined OR and guard. In particular, repeated OR
    // alternatives can cause a false guard to be evaluated more than once.
    (@parse [$receipt:ident $name:ident] [$($attributes:tt)*] [$($arms:tt)*];
        $first:tt $(| $alternative:tt)* $(if $guard:expr)? =>
        $body:expr, $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse [$receipt $name] []
            [$($arms)*
                $($attributes)*
                $first $(| $alternative)* $(if $guard)? =>
                    $crate::commands::dispatch_receipt::with_receipt!(
                        @body [$receipt $name] [$first $(| $alternative)*] $body
                    ),
            ]; $($remaining)*
        )
    };
    (@parse [$receipt:ident $name:ident] [$($attributes:tt)*] [$($arms:tt)*];
        $first:tt $(| $alternative:tt)* $(if $guard:expr)? =>
        $body:block $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse [$receipt $name] []
            [$($arms)*
                $($attributes)*
                $first $(| $alternative)* $(if $guard)? =>
                    $crate::commands::dispatch_receipt::with_receipt!(
                        @body [$receipt $name] [$first $(| $alternative)*] $body
                    ),
            ]; $($remaining)*
        )
    };
    (@parse $operands:tt $attributes:tt $arms:tt; $($remaining:tt)*
    ) => {
        compile_error!("with_receipt! expects literal/OR, identifier, or wildcard arms with optional guards and cfg attributes")
    };

    // This expression stays inside the selected arm and follows its guard.
    // Keep the body as the final expression, including return/?/break/continue.
    (@body [$receipt:ident $name:ident]
        [$first:literal $(| $alternative:literal)*] $body:expr
    ) => {{
        if let Some(__receipt) = $receipt {
            __receipt.record_native(
                $crate::commands::dispatch_receipt::with_receipt!(
                    @identity $name; [$first $(| $alternative)*]
                ),
            );
        }
        $body
    }};
    (@body $operands:tt [$binding:ident] $body:expr) => { $body };
    (@body $operands:tt [_] $body:expr) => { $body };
    (@body $operands:tt [$($pattern:tt)*] $body:expr) => {
        compile_error!("with_receipt! expects literal/OR, identifier, or wildcard patterns")
    };

    (@identity $name:ident; [$literal:literal]) => {
        const { $crate::commands::metadata::native_literal($literal) }
    };
    (@identity $name:ident; [$first:literal $(| $alternative:literal)+]) => {
        match $name {
            $first => const { $crate::commands::metadata::native_literal($first) },
            $(
                $alternative => const {
                    $crate::commands::metadata::native_literal($alternative)
                },
            )+
            _ => unreachable!("receipt arm lost its exact literal"),
        }
    };

    ($receipt:expr, $name:expr, { $($arms:tt)* }) => {{
        let __receipt = $receipt;
        let __name: &[u8] = $name;
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse [__receipt __name] [] []; $($arms)* ,
        )
    }};
}

pub(crate) use with_receipt;

#[cfg(test)]
mod tests {
    use crate::commands::metadata::NativeIndex;
    use std::{any::TypeId, cell::Cell};

    #[derive(Default)]
    struct Recorder(Cell<usize>);

    impl Recorder {
        fn record_native(&self, _: NativeIndex) {
            self.0.set(self.0.get() + 1);
        }
    }

    fn type_id<T: 'static>(_: T) -> TypeId {
        TypeId::of::<T>()
    }

    #[test]
    fn alternatives_share_one_body_and_record_before_entering_it() {
        fn selected(name: &[u8]) -> TypeId {
            let recorder = Recorder::default();
            with_receipt!(Some(&recorder), name, {
                b"GET" | b"SET" | b"MGET" => {
                    assert_eq!(recorder.0.get(), 1);
                    type_id(|| ())
                }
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
        let recorder = Recorder::default();
        let guards = Cell::new(0);
        let selected = with_receipt!(Some(&recorder), b"GET", {
            b"GET" | b"GET" | b"SET" if {
                guards.set(guards.get() + 1);
                false
            } => panic!("false guard entered its body"),
            #[cfg(any())]
            b"GET" if disabled_guard_must_not_resolve() => disabled_body_must_not_resolve(),
            #[cfg(test)]
            b"GET" if {
                assert_eq!(recorder.0.get(), 0);
                guards.set(guards.get() + 1);
                true
            } => {
                assert_eq!(recorder.0.get(), 1);
                7
            }
            _ => 0
        });
        assert_eq!(selected, baseline);
        assert_eq!(guards.get(), baseline_guards.get());
        assert_eq!(recorder.0.get(), 1);
    }

    #[test]
    fn prefix_binding_is_rebound_without_recording_a_miss() {
        let recorder = Recorder::default();
        let prefix = b"outer binding";
        let result = with_receipt!(Some(&recorder), b"FT.SUGADD", {
            prefix if prefix.starts_with(b"FT.") => {
                assert_eq!(prefix, b"FT.SUGADD");
                prefix.len()
            }
            _ => 0,
        });
        assert_eq!(result, 9);
        assert_eq!(prefix, b"outer binding");
        assert_eq!(recorder.0.get(), 0);
        let guard_only = with_receipt!(Some(&recorder), b"TIMESERIES.MGET", {
            name if name.starts_with(b"TIMESERIES.") => 7,
            _ => 0,
        });
        assert_eq!(guard_only, 7);
        assert_eq!(recorder.0.get(), 0);
        with_receipt!(Some(&recorder), b"UNKNOWN", {
            _ => assert_eq!(recorder.0.get(), 0),
        });
    }

    #[test]
    fn none_receipt_and_operands_are_evaluated_once() {
        let receipts = Cell::new(0);
        let names = Cell::new(0);
        let result = with_receipt!(
            {
                receipts.set(receipts.get() + 1);
                None::<&Recorder>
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
        assert_eq!((result, receipts.get(), names.get()), (3, 1, 1));
    }

    #[test]
    fn return_question_mark_and_fn_once_keep_their_original_scope() {
        fn run(name: &[u8], payload: String) -> Result<usize, &'static str> {
            let emit = move || payload.into_bytes().len();
            let length = with_receipt!(None::<&Recorder>, name, {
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
        for name in [b"SKIP".as_slice(), b"GET", b"STOP", b"MGET"] {
            with_receipt!(None::<&Recorder>, name, {
                b"SKIP" => continue,
                b"STOP" => break,
                _ => count += 1,
            });
        }
        assert_eq!(count, 1);
    }
}
