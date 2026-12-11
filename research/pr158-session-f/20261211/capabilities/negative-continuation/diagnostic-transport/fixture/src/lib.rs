use std::fmt::Debug;
pub struct DiagnosticProbe;

// Cargo transport only; there is no Nazo-State dependency.
pub fn diagnostic_mode_witness(probe: &DiagnosticProbe) {
    probe.missing_diagnostic_probe_method();
}
