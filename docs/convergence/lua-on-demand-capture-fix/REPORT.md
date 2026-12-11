# Cold closure borrow-capture correction

The first published native resource candidate e97b5a09177f3f16ac79c3224478cb348a143eb2 was source-reviewed and formatted, not product-typechecked. Root subsequently found that a starter borrowed mutably from the factory outside the cold closure is captured together with a mutable assignment to that factory. The independent minimal Rust language probe produces E0499.

The correction obtains the independent shared Arc through factory.as_ref() before the closure and takes starter via factory.as_mut() only inside the closure. This preserves the same cold mutex, STOPPED fence, spawn/channel/source lease order, failure retry and hot sender branch. The standalone corrected probe typechecks. Both probes use Rust1.100.1 metadata-only under the same nonblocking shared resource flock and are not product validation for the required Rust1.100.0. No native storage, command scope, test expectation, protocol or performance threshold changed. The original e97 source and its actual CI outcomes remain separately addressable.

The actual resource gate still must build and run the immutable corrected candidate with Rust1.100.0 native release, retain both real ELFs and execute eleven positives plus the precise98-byte negative. Until then no product pass or performance result is asserted.
