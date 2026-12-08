#!/usr/bin/env python3
"""Compare the original serial rotation with staged rotation on a named volume.
Usage: python bench/rotation.py /path/on/test-volume > rotation.csv
One short Write and a one-row image per cut. Each trial gets a fresh database.
"""
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
VOLUME = Path(sys.argv[1]).resolve()
VOLUME.mkdir(exist_ok=True, parents=True)
BASE = r"""
impl Disk {
    // First candidate: both new headers were installed under the journal gate.
    // No sealed-WAL footer was required in this earlier representation.
    pub(crate) fn original_rotation(&mut self) -> io::Result<Cut> {
        let reservation = self.reserve_cut()?;
        let cut = reservation.0;
        let next = self.generation.checked_add(1).ok_or_else(|| invalid("generation exhausted"))?;
        self.usable = false;
        self.wal.sync_all()?;
        let name = wal_name(next);
        install_small(&self.dir, &name, &header(LOG, &self.id, next))?;
        let wal = OpenOptions::new().append(true).open(self.dir.join(name))?;
        install_small(&self.dir, "manifest", &header(META, &self.id, next))?;
        self.wal = wal.into();
        self.generation = next;
        self.seq = 0;
        self.usable = true;
        Ok(cut)
    }
}
"""
MAIN = r"""
#![allow(dead_code)]
mod disk;
use disk::{Change, Disk};
use std::{env, path::Path, time::Instant};
fn main() {
    let args: Vec<_> = env::args().collect();
    let mut disk = Disk::open(Path::new(&args[1]), false, |_| Ok(())).unwrap();
    for i in 0..50u64 {
        disk.append(&[Change::Put(b"k", &i.to_le_bytes(), 0)]).unwrap();
        let start = Instant::now();
        let prepared = if &args[2] == "staged" {
            Some(disk.reserve_cut().unwrap().prepare().unwrap())
        } else { None };
        let cut_start = Instant::now();
        let cut = match prepared {
            Some(prepared) => disk.rotate_prepared(prepared).unwrap(),
            None => disk.original_rotation().unwrap()
        };
        let released = Instant::now();
        cut.install(|s|s.put(b"k", &i.to_le_bytes(), 0)).unwrap();
        let done = Instant::now();
        println!("{},{},{},{},{},{},{}", args[2], args[3], i,
            (cut_start-start).as_nanos(), (released-cut_start).as_nanos(),
            (done-released).as_nanos(), (done-start).as_nanos());
    }
}
"""
with tempfile.TemporaryDirectory() as build, tempfile.TemporaryDirectory(dir=VOLUME) as data:
    build, data = Path(build), Path(data)
    (build / "src").mkdir()
    (build / "Cargo.toml").write_text(
        '[package]\nname="rotation"\nversion="0.0.0"\nedition="2024"\n'
        '[workspace]\n[features]\ngroup-sync=[]\noffset-cut=[]\npreflush-cut=[]\n[dependencies]\ncrc32fast="1.5"\n'
    )
    disk = (ROOT / "src/disk.rs").read_text()
    (build / "src/disk.rs").write_text(disk + BASE)
    (build / "src/main.rs").write_text(MAIN)
    subprocess.run(["cargo", "build", "--quiet", "--target-dir", str(build / "out")], cwd=build, check=True)
    print("variant,pass,round,prep_ns,gate_ns,install_ns,total_ns", flush=True)
    for i, variant in enumerate(("serial", "staged", "staged", "serial")):
        subprocess.run([str(build / "out/debug/rotation"), str(data / str(i)), variant, str(i)], check=True)
