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
    page.evaluate("""async arch => {
        const bindings = await import("./index.js");
        const {memory} = await bindings.default();
        const db = await bindings.open({encoding: "bytes"});
        const key = Uint8Array.of(1);
        db.set(key, key);
        const first = db.get(key);
        const users = await bindings.open();
        users.set("用户", { id: 7 });
        // Detach both cached views. Exercise addresses above 4 GiB on Memory64.
        memory.grow(arch === "wasm64" ? 65536n : 1);
        if (users.get("用户").id !== 7) throw Error("UTF-8 key after memory growth");
        users.close();
        assertValue(1);
        // Separate bindings can share an imported JS helper but never a memory view.
        const other = await import(`./${arch}/browser.js?second`);
        await other.default();
        const second = new other.Store();
        second.set(key, Uint8Array.of(2));
        if (second.get(key)[0] !== 2) throw Error("second instance");
        assertValue(1);
        second.free();
        const large = new Uint8Array(4 * 1024 * 1024).fill(7);
        for (let i = 0; i < 3; i++) {
            db.set(key, large);
            assertValue(7);
            db.delete(key);
        }
        db.set(key, Uint8Array.of(9));
        assertValue(9);
        if (first[0] !== 1) throw Error("detached result");
        db.close();

        function assertValue(expected) {
            if (db.get(key).at(-1) !== expected) throw Error("memory growth round trip");
        }
    }""", arch)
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
