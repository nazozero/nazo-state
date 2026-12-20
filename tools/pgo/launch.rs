//! Native Linux TLS package entry. No resident supervisor or configuration parser.
#![forbid(unsafe_code)]

use std::{env, io, os::unix::process::CommandExt, process::Command};

fn main() -> io::Result<()> {
    // Configuration files may enable TLS. Only the server may interpret them.
    // An option-like value can select the capable image but cannot enable TLS.
    let capable = env::args_os()
        .skip(1)
        .any(|arg| arg == "--config" || arg.as_encoded_bytes().starts_with(b"--tls-"));
    let image = if capable { "tls" } else { "plain" };
    let path = env::current_exe()?
        .with_file_name(image)
        .join("nazo-state-server");
    Err(Command::new(path).args(env::args_os().skip(1)).exec())
}
