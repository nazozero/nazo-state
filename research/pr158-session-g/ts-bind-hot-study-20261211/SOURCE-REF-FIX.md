# First execution input failure and exact source publication correction

The original hot run48851457700 at 62842f7929a201ac77bd74ade664c5cb31ee885a passed its authorization gate, then failed fetching historical local commit713a2bccf162bc90810b81d910f7ec45e80174b0. The original 13-member artifact remains intact; its fetch returned128 before either product build, with zero ELF bodies and no measurement stages. It is not a product or performance result.

The historical commit and already published c847e20f48c6efda07362f6c823f10a352cf8e9f have the identical full Git tree dfa4907ceafbcbce01760807b0b113944e572e89. This change replaces only the four inheritance commit references. Every helper blob and SHA256, the original product pair, all runtime algorithms, every measurement and gate are unchanged. The measurement hash remains29da91b047ee113be2d4ee661a7c3764e0109b0e47e32caad89763311217f35e. Native remote fetch of all three effective inherited refs was successful before publication.

The v2 reviews still cover the unchanged algorithms; two new narrow reviews bind the complete current 12-file runtime map and exact four-string contract delta. This prepared correction is not attached to the branch; a separate active child enables the first actual product execution through a new push, without rerunning or overwriting the failed job. No completed measurement is repeated. The cold proposal remains disabled.

Small original failure records, publication equivalence, new freeze and reviews are in review/source-ref-v3. The original ZIP, full source receipts and decoded job log remain in their already preserved external locations and are not duplicated here.
