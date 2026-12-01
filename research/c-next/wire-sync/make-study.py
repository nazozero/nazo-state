#!/usr/bin/env python3
"""Create one controlled ELF from the frozen source. Changes are study-only."""
from pathlib import Path

path = Path("crates/nazo-state-server/src/main.rs")
s = path.read_text()
def replace(s, old, new):
    assert s.count(old) == 1, old
    return s.replace(old, new)
s = replace(s, "    partial: Option<Instant>,\n}", "    partial: Option<Instant>,\n    rx_uninit: bool,\n}")
s = replace(s, "            partial: None,\n", """            partial: None,
            rx_uninit: std::env::var_os("NAZO_SYNC_RX").is_some_and(|v| v == "uninit"),
""")
s = replace(s, """        self.rx.resize(end, 0);
        let result = self.socket.read(&mut self.rx[len..]);""", """        let result = if self.rx_uninit {
            self.rx.reserve(end - len);
            let received = unsafe {
                // recv runs synchronously against spare capacity for exactly
                // the range that the zeroing path gives to TcpStream::read.
                libc::recv(
                    self.socket.as_raw_fd(),
                    self.rx.spare_capacity_mut().as_mut_ptr().cast(),
                    end - len,
                    0,
                )
            };
            if received < 0 {
                Err(io::Error::last_os_error())
            } else {
                let received = received as usize;
                // Linux initialized exactly this many bytes in the reserved
                // range and cannot return a count larger than that range.
                unsafe { self.rx.set_len(len + received) };
                Ok(received)
            }
        } else {
            self.rx.resize(end, 0);
            self.socket.read(&mut self.rx[len..])
        };""")
path.write_text(s)

