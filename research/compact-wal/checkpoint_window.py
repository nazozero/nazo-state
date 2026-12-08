"""Measure expiry-aware sharing against the #145 checkpoint rule.
Run in a checkout with Python 3, Rust 1.100, cc and a local filesystem:
    python3 research/physical-costs-146/checkpoint_window.py OUTPUT_DIR
Uses the frozen #144 gate/driver. Both arms differ only in checkpoint eligibility.
"""
import csv
import hashlib
import math
import os
from pathlib import Path
import shutil
from statistics import median
import subprocess
import sys
import tempfile

OLD = """                if first.is_none()
                    && let Some(next) = next
                {
                    // No live row can expire between a peer's arrival and the
                    // upcoming root replacement. Writers are still excluded.
                    // Peers arriving after this boundary perform a fresh cut.
                    self.checkpoint_capture.store(next, Ordering::Release);
                    shareable = true;
                }
"""
NEW = """                let stable = first.is_none();
                #[cfg(feature = "fixed-clock")]
                let stable = stable || self.clock.is_some();
                if stable && let Some(next) = next {
                    // A waiter must have enrolled before this boundary. With a
                    // fixed UTC mapping the same bytes also cover that caller
                    // while every finite deadline in the image remains live.
                    self.checkpoint_capture.store(next, Ordering::Release);
                    shareable = first.is_none_or(|deadline| Instant::now() < deadline);
                }
"""
FROZEN = "38142bf0620f160db033fdab6a06fa673f9af5ea"

def change(source, old, new):
    assert source.count(old) == 1, old
    return source.replace(old, new)

def previous(name):
    path = "research/full-path-after-143/" + name
    return subprocess.check_output(["git", "show", FROZEN + ":" + path],text=True)

def main():
    root = Path.cwd()
    output = Path(sys.argv[1]).resolve()
    output.mkdir(parents=True,exist_ok=True)
    if subprocess.run(["git","cat-file","-e",FROZEN],capture_output=True).returncode:
        subprocess.run(["git","fetch","--depth=1","--no-tags","origin",FROZEN],check=True)
    with tempfile.TemporaryDirectory(dir=output) as work:
        work = Path(work)
        consumer = previous("checkpoint.rs")
        consumer = change(consumer,"let store = WriteStore::open_with_shards(dir.join(\"db\"), 8)?;",
            """let store = if mode == "resampled" {
                WriteStore::open_with_shards(dir.join("db"),8)?
            } else {
                WriteStore::open_with_shards_and_clock(dir.join("db"),8,nazo_state::FixedClock::new())?
            };""")
        consumer = change(consumer, """if mode == "ttl" {
        store.put(b"timer", b"live", Some(Instant::now()+Duration::from_secs(120)))?;
    }""", """let crossing = matches!(mode, "cross" | "post");
    let timer = Instant::now() + Duration::from_secs(if crossing { 1 } else { 600 });
    store.put(b"timer", b"live", Some(timer))?;
    fs::write(dir.join("live"), if crossing { "no" } else { "yes" })?;""")
        consumer = change(consumer,'} else if mode=="late" {','} else if matches!(mode, "late" | "post") {')
        consumer = change(consumer,'wait(|| dir.join("hit").exists());','''wait(|| dir.join("hit").exists());
            if mode == "post" { thread::sleep(timer.saturating_duration_since(Instant::now()) + Duration::from_millis(10)); }''')
        consumer = change(consumer, "    Ok(())\n}\n\nfn main()", '''    let live = fs::read_to_string(dir.join("live"))? == "yes";
    store.read(b"timer", |value| assert_eq!(value,live.then_some(b"live".as_slice())))?;
    Ok(())
}

fn main()''')
        (work / "checkpoint.rs").write_text(consumer)
        # Both arms use the same enrollment indicator and serialize executor.
        # Capture count at exact encoding completion, and delay the first image
        # past its *actual* earliest deadline in the pre-capture counterexample.
        inject = '''if std::env::var("CASE").as_deref() == Ok("cross") && first.is_some() {
                    let due = first.unwrap();
                    std::thread::sleep(due.saturating_duration_since(Instant::now()) + std::time::Duration::from_millis(10));
                }
                {
                    use std::io::Write;
                    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(std::env::var_os("IMAGES").unwrap())?;
                    writeln!(log, "{count}")?;
                }
                '''
        dirs = []
        for arm, rule in (("base",OLD),("candidate",NEW)):
            d = work / arm
            d.mkdir()
            for item in ("src","crates"):
                shutil.copytree(root / item,d / item)
            for item in ("Cargo.toml","Cargo.lock","rust-toolchain.toml"):
                shutil.copy(root/item,d/item)
            p = d / "src/durable.rs"
            source = p.read_text()
            source = change(source,NEW if NEW in source else OLD,rule)
            p.write_text(change(source,"let next = self\n                    .checkpoint_capture",inject+"let next = self\n                    .checkpoint_capture"))
            dirs.append(d)
        driver = previous("checkpoint.py")
        driver = change(driver,'"--features","persistence"','"--features","fixed-clock"')
        driver = change(driver,'modes=["overlap","single"] if run else ["overlap","single","late","serial","ttl","sync-error","kill"]',
            'modes=["ttl","single"] if run else ["ttl","single","serial","late","cross","post","resampled","sync-error","kill"]')
        driver = change(driver,'if mode in ["overlap","single"]','if mode in ["ttl","single"]')
        driver = change(driver,'"MODE":mode}', '"MODE":"late" if mode=="post" else mode, "CASE":mode,"IMAGES":str(d/"images")}')
        a = driver.index('                            expected=(n')
        b = driver.index('                            assert count==expected',a)
        driver = driver[:a]+'''                            if mode in ["sync-error","retire-error","single"]: expected=1
                            elif mode in ["cross","post"]: expected=2
                            elif arm=="A" or mode in ["resampled","serial"]: expected=n
                            elif mode=="late": expected=2
                            else: expected=1
                            live_rows=list(map(int,(d/"images").read_text().splitlines()))
                            assert live_rows == ([17,16] if mode in ["cross","post"] else [17]*count), (arm,mode,live_rows)
'''+driver[b:]
        script = work / "checkpoint.py"
        script.write_text(driver)
        subprocess.run([sys.executable,script,*dirs,output],check=True)
    rows = list(csv.DictReader((output/"checkpoint.csv").open()))
    for fmt in ["ordinary","extent"]:
        for mode in ["ttl","single"]:
            subset=[r for r in rows if r["format"]==fmt and r["mode"]==mode]
            group={a:sorted((r for r in subset if r["arm"]==a),key=lambda r:int(r["round"])) for a in "AB"}
            pairs=list(zip(group["A"],group["B"],strict=True))
            for metric in ["images","wchar","elapsed_ns"]:
                print("CHECKPOINT",fmt,mode,metric,"baseline",median(int(a[metric]) for a,b in pairs),
                      "candidate",median(int(b[metric]) for a,b in pairs),"paired",median(int(b[metric])/int(a[metric]) for a,b in pairs))
if __name__ == "__main__":
    main()
