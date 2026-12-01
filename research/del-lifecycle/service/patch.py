#!/usr/bin/env python3
"""Add a lifecycle path and sampling ablation to the exact #82 harness sources."""
from pathlib import Path

root = Path("acceptance/closed")

def edit(name, fn):
    p = root / name
    p.write_text(fn(p.read_text()))

def change(s, old, new):
    assert s.count(old) == 1, (old, s.count(old))
    return s.replace(old, new)

def main(s):
    s = "mod lifecycle;\n" + s
    s = change(s, "    let mut workers = Vec::new();", '''    let observe = std::env::var("DEL83_OBSERVE").as_deref() != Ok("light");
    let mut sampler_count = 0;
    let mut sampler_cpu_ns = 0;
    let mut sampler_wall_ns = 0;
    let mut workers = Vec::new();''')
    s = change(s, "            match rx.recv_timeout(Duration::from_millis(100)) {", '''            let next = if observe {
                rx.recv_timeout(Duration::from_millis(100))
            } else {
                rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            };
            match next {''')
    s = change(s, "                    let a = resources::usage(std::process::id(), ticks);", '''                    let sampler_start = Instant::now();
                    let sampler_cpu_start = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID);
                    let a = resources::usage(std::process::id(), ticks);''')
    s = change(s, "                    total_peak.observe(total);", '''                    total_peak.observe(total);
                    sampler_count += 1;
                    sampler_cpu_ns += cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID) - sampler_cpu_start;
                    sampler_wall_ns += sampler_start.elapsed().as_nanos() as u64;''')
    s = change(s, '"clock_check_interval_operations_per_worker":64*c.pipeline,', '''"periodic_samples":sampler_count,"periodic_observer_cpu_ns":sampler_cpu_ns,
        "periodic_observer_wall_ns":sampler_wall_ns,"periodic_observer_enabled":observe,
        "clock_check_interval_operations_per_worker":64*c.pipeline,''')
    s = change(s, '        "redis" | "valkey" | "nazo-wire" => {\n            let mut b', '''        "redis" | "valkey" | "nazo-wire" if std::env::var("DEL83_STAGES").as_deref() == Ok("1") => {
            lifecycle::run(c, d, path, ticks)
        }
        "redis" | "valkey" | "nazo-wire" => {
            let mut b''')
    return s

def engines(s):
    first = s.index("        if initialize {", s.index("impl Server {"))
    last = s.index("        if c.wire_mget != 0 {", first)
    original = s[first:last]
    block = original.removeprefix("        if initialize {\n").removesuffix("        }\n")
    assert block.startswith("            let ttl")
    block = "\n".join(line[4:] for line in block.splitlines()) + "\n"
    s = s[:first] + "        if initialize {\n            s.populate(c, d, &mut client)?;\n        }\n" + s[last:]
    insert = '''    pub(crate) fn populate(&self, c: &Config, d: &Data, client: &mut resp::Client) -> Result<()> {
''' + block + '''        Ok(())
    }
    pub(crate) fn lifecycle_address(&self) -> &str {
        &self.address
    }
    pub(crate) fn signal_stop(&mut self) -> Result<std::process::ExitStatus> {
        if self.child.try_wait().map_err(err)?.is_some() {
            return Err("server exited before observation ended".into());
        }
        // Send the same conventional shutdown signal to all deployed servers.
        if unsafe { libc::kill(self.child.id() as i32, libc::SIGTERM) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        self.child.wait().map_err(err)
    }
'''
    return change(s, "    pub fn clean_stop(&mut self)", insert + "    pub fn clean_stop(&mut self)")

edit("main.rs", main)
edit("engines.rs", engines)
