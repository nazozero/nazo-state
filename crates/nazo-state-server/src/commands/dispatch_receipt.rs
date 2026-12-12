//! Attach a native identity to the arm selected by the existing dispatch.
//!
//! The selector returns a literal ordinal and an optional constant identity;
//! the second integer match contains each original body exactly once. Unguarded
//! literal alternatives only duplicate the small selector. A guarded OR keeps
//! its original combined guard and uses an additional literal match to select
//! the identity, preserving the original Rust match's guard evaluation.
//! Neither selection step wraps a body in a closure or a loop.
//!
//! This internal macro accepts literal/OR patterns, identifier guards, a final
//! wildcard, and `#[cfg(...)]` attributes. Other pattern forms and attributes
//! are deliberately unsupported. The 96 ordinals cover both native matches
//! while keeping their expansion below the default macro recursion limit.
//! The receipt operand must have a known `Option<&Receipt>` type; tests may use
//! a recorder with the same `record_native(NativeIndex)` operation.

macro_rules! with_receipt {
    // Complete the two matches only after collecting their complete arm lists;
    // a macro invocation cannot expand directly into a list of match arms.
    (@parse [$receipt:ident $name:ident] [$($available:literal)*]
        [$enabled:meta] [$($selectors:tt)*] [$($bodies:tt)*];
    ) => {{
        let (__ordinal, __identity): (
            usize,
            Option<$crate::commands::metadata::NativeIndex>,
        ) = match $name {
            $($selectors)*
        };
        if let (Some(__receipt), Some(__identity)) = ($receipt, __identity) {
            __receipt.record_native(__identity);
        }
        match __ordinal {
            $($bodies)*
            _ => unreachable!("receipt selector returned an absent arm"),
        }
    }};

    // Appending a comma at entry lets expression arms omit their final comma.
    (@parse $operands:tt $available:tt [$enabled:meta]
        $selectors:tt $bodies:tt; , $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse $operands $available [$enabled] $selectors $bodies;
            $($remaining)*
        )
    };

    // Fold cfg attributes into one predicate, reusable for every alternative
    // without coupling the attribute and literal repetition lengths.
    (@parse $operands:tt $available:tt [$enabled:meta]
        $selectors:tt $bodies:tt;
        #[cfg($condition:meta)] $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse $operands $available [all($enabled, $condition)]
            $selectors $bodies; $($remaining)*
        )
    };

    // Unguarded exact alternatives share one body and have constant selectors.
    (@parse [$receipt:ident $name:ident] [$ordinal:literal $($available:literal)*]
        [$enabled:meta] [$($selectors:tt)*] [$($bodies:tt)*];
        $first:literal $(| $alternative:literal)* => $body:expr, $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse [$receipt $name] [$($available)*] [all()]
            [$($selectors)*
                #[cfg($enabled)]
                $first => ($ordinal, Some(const {
                    $crate::commands::metadata::native_literal($first)
                })),
                $(
                    #[cfg($enabled)]
                    $alternative => ($ordinal, Some(const {
                        $crate::commands::metadata::native_literal($alternative)
                    })),
                )*
            ]
            [$($bodies)* #[cfg($enabled)] $ordinal => $body,];
            $($remaining)*
        )
    };
    (@parse [$receipt:ident $name:ident] [$ordinal:literal $($available:literal)*]
        [$enabled:meta] [$($selectors:tt)*] [$($bodies:tt)*];
        $first:literal $(| $alternative:literal)* => $body:block $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse [$receipt $name] [$($available)*] [all()]
            [$($selectors)*
                #[cfg($enabled)]
                $first => ($ordinal, Some(const {
                    $crate::commands::metadata::native_literal($first)
                })),
                $(
                    #[cfg($enabled)]
                    $alternative => ($ordinal, Some(const {
                        $crate::commands::metadata::native_literal($alternative)
                    })),
                )*
            ]
            [$($bodies)* #[cfg($enabled)] $ordinal => $body,];
            $($remaining)*
        )
    };

    // Keep guards in their original order and original binding scope. Prefix
    // and wildcard selectors return None, rather than recording a catalog miss.
    (@parse [$receipt:ident $name:ident] [$ordinal:literal $($available:literal)*]
        [$enabled:meta] [$($selectors:tt)*] [$($bodies:tt)*];
        $first:tt $(| $alternative:tt)* $(if $guard:expr)? =>
        $body:expr, $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse [$receipt $name] [$($available)*] [all()]
            [$($selectors)*
                #[cfg($enabled)]
                $first $(| $alternative)* $(if $guard)? => (
                    $ordinal,
                    $crate::commands::dispatch_receipt::with_receipt!(
                        @identity $name; [$first $(| $alternative)*]
                    ),
                ),
            ]
            [$($bodies)*
                #[cfg($enabled)]
                $ordinal => $crate::commands::dispatch_receipt::with_receipt!(
                    @body $name; [$first $(| $alternative)*] $body
                ),
            ]; $($remaining)*
        )
    };
    (@parse [$receipt:ident $name:ident] [$ordinal:literal $($available:literal)*]
        [$enabled:meta] [$($selectors:tt)*] [$($bodies:tt)*];
        $first:tt $(| $alternative:tt)* $(if $guard:expr)? =>
        $body:block $($remaining:tt)*
    ) => {
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse [$receipt $name] [$($available)*] [all()]
            [$($selectors)*
                #[cfg($enabled)]
                $first $(| $alternative)* $(if $guard)? => (
                    $ordinal,
                    $crate::commands::dispatch_receipt::with_receipt!(
                        @identity $name; [$first $(| $alternative)*]
                    ),
                ),
            ]
            [$($bodies)*
                #[cfg($enabled)]
                $ordinal => $crate::commands::dispatch_receipt::with_receipt!(
                    @body $name; [$first $(| $alternative)*] $body
                ),
            ]; $($remaining)*
        )
    };

    (@parse $operands:tt [] $enabled:tt $selectors:tt $bodies:tt;
        $($remaining:tt)+
    ) => {
        compile_error!("with_receipt! supports at most 96 original match arms")
    };
    (@parse $operands:tt $available:tt $enabled:tt $selectors:tt $bodies:tt;
        $($remaining:tt)+
    ) => {
        compile_error!("with_receipt! expects literal/OR, identifier, or wildcard arms with optional guards and cfg attributes")
    };

    (@identity $name:ident; [$literal:literal]) => {
        Some(const { $crate::commands::metadata::native_literal($literal) })
    };
    (@identity $name:ident; [$first:literal $(| $alternative:literal)+]) => {
        Some(match $name {
            $first => const { $crate::commands::metadata::native_literal($first) },
            $(
                $alternative => const {
                    $crate::commands::metadata::native_literal($alternative)
                },
            )+
            _ => unreachable!("guarded receipt arm lost its exact literal"),
        })
    };
    (@identity $name:ident; [$binding:ident]) => { None };
    (@identity $name:ident; [_]) => { None };

    (@body $name:ident; [$binding:ident] $body:expr) => {{
        let $binding = $name;
        let _ = $binding;
        $body
    }};
    (@body $name:ident; [$($pattern:tt)+] $body:expr) => {{ $body }};

    ($receipt:expr, $name:expr, { $($arms:tt)* }) => {{
        let __receipt = $receipt;
        let __name: &[u8] = $name;
        $crate::commands::dispatch_receipt::with_receipt!(
            @parse [__receipt __name]
            [0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15
             16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31
             32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47
             48 49 50 51 52 53 54 55 56 57 58 59 60 61 62 63
             64 65 66 67 68 69 70 71 72 73 74 75 76 77 78 79
             80 81 82 83 84 85 86 87 88 89 90 91 92 93 94 95]
            [all()] [] []; $($arms)* ,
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
            #[cfg(all())]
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
            #[cfg(all())]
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
