"""Exchange ordinary WAL bytes between Chromium and real native test processes."""
import base64
import os
from pathlib import Path
import subprocess
import tempfile

from playwright.sync_api import expect, sync_playwright

EXCHANGE = """([encoded, action]) => new Promise((resolve, reject) => {
    const worker = new Worker("./browser-recovery.js", {type: "module"});
    worker.onerror = event => reject(Error(event.message));
    worker.onmessage = ({data}) => {
        if (typeof data === "string") reject(Error(data));
        else resolve(new Uint8Array(data).toBase64());
        worker.terminate();
    };
    worker.postMessage({wal: Uint8Array.fromBase64(encoded), phase: action});
})"""


def phase(directory, action):
    subprocess.run(
        ["cargo", "test", "-q", "--locked", "-p", "nazo-state",
         "--features", "persistence", "--test", "cross_recovery"],
        env=dict(os.environ, NAZO_CROSS_DIR=str(directory), NAZO_CROSS_PHASE=action),
        check=True,
    )


def exchange(page, source, dest, action):
    wal = base64.b64encode(source.read_bytes()).decode()
    result = page.evaluate(EXCHANGE, [wal, action])
    dest.mkdir()
    (dest / "state.wal").write_bytes(base64.b64decode(result))


def simulate_no_memory64(route):
    # Scope the unsupported probe to the loader in both windows and workers.
    source = route.fetch().text()
    route.fulfill(content_type="text/javascript",
                  body="const WebAssembly = {validate: () => false};\n" + source)


def open_page(browser, arch):
    page = browser.new_page()
    if arch == "wasm32":
        page.route("http://127.0.0.1:8789/browser.js", simulate_no_memory64)
    page.on("pageerror", lambda error: print(error.stack))
    loaded = set()
    page.on("request", lambda r: loaded.add(r.url) if r.url.endswith(".wasm") else None)
    page.goto("http://127.0.0.1:8789/browser.html")
    expect(page.locator("output")).to_have_text("Passed", timeout=15000)
    assert loaded == {f"http://127.0.0.1:8789/{arch}/browser_bg.wasm"}, loaded
    if arch == "wasm64":
        page.evaluate("""async () => {
            const bindings = await import("./browser.js");
            const {memory} = await bindings.default();
            // Add 4 GiB of virtual address space before crossing the JS/Rust boundary.
            memory.grow(65536n);
            const db = new bindings.Store();
            const key = Uint8Array.of(1);
            db.put(key, new Uint8Array(4 * 1024 * 1024).fill(7));
            if (db.get(key).at(-1) !== 7) throw Error("Memory64 round trip");
            db.free();
        }""")
    return page


with sync_playwright() as api, tempfile.TemporaryDirectory() as temp:
    browser = api.chromium.launch(channel="chrome")
    pages = {arch: open_page(browser, arch) for arch in ("wasm64", "wasm32")}
    for arch, other in (("wasm32", "wasm64"), ("wasm64", "wasm32")):
        print(f"native -> {arch} -> {other} -> native -> {arch} -> native", flush=True)
        a, relay, b, c = (Path(temp) / f"{arch}-{name}" for name in ("a", "relay", "b", "c"))
        phase(a, "write")
        exchange(pages[arch], a / "state.wal", relay, "checkpoint")
        exchange(pages[other], relay / "state.wal", b, "relay")
        phase(b, "browser")
        exchange(pages[arch], b / "export.wal", c, "ack")
        phase(c, "read")
    browser.close()
