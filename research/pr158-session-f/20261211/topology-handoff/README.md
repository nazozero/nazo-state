# Checked TimeSeries topology interface handoff to session G

This focused additive patch applies after F cluster save commit fd4f648f7c6a4225071186e6448045717e7799e8 (also at F head 2d9daaf). It shares Search's State-locked fence check with TimeSeries and retains the old interface until the real callers are converted.

The candidate-only helper test passed in the composed 146/146 O0 server libtest recorded in ../common. No performance measurement and no end-to-end TS.MGET/MRANGE/QUERYINDEX fence claim. G owns these callers and their common regression gates. Apply the helper together with callers; the production helper is not independently enabled here, avoiding an unused interface in the published production tree.

Preserve the explicit TimeSeries topology source with Cluster disabled. The checked helper concerns the native Cluster source only. A shared save failure must reject a query; a private failed draft must leave the existing topology usable.
