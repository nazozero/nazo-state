"""Exchange ordinary WAL bytes between Chromium and real native test processes."""
import base64
import os
from pathlib import Path
import subprocess
import tempfile

from playwright.sync_api import expect, sync_playwright

EXCHANGE = """([encoded, updated]) => new Promise((resolve, reject) => {
    const worker = new Worker("./browser-recovery.js", {type: "module"});
    worker.onerror = event => reject(Error(event.message));
    worker.onmessage = ({data}) => {
        if (typeof data === "string") reject(Error(data));
        else resolve(new Uint8Array(data).toBase64());
        worker.terminate();
    };
    worker.postMessage({wal: Uint8Array.fromBase64(encoded), updated});
})"""


def phase(directory, action):
    subprocess.run(
        ["cargo", "test", "-q", "--locked", "-p", "nazo-state",
         "--features", "persistence", "--test", "cross_recovery"],
        env=dict(os.environ, NAZO_CROSS_DIR=str(directory), NAZO_CROSS_PHASE=action),
        check=True,
    )


def exchange(page, source, dest, updated):
    wal = base64.b64encode(source.read_bytes()).decode()
    result = page.evaluate(EXCHANGE, [wal, updated])
    dest.mkdir()
    (dest / "state.wal").write_bytes(base64.b64decode(result))


with sync_playwright() as api, tempfile.TemporaryDirectory() as temp:
    browser = api.chromium.launch(channel="chrome")
    page = browser.new_page()
    page.on("pageerror", lambda error: print(error.stack))
    page.goto("http://127.0.0.1:8789/browser.html")
    expect(page.locator("output")).to_have_text("Passed", timeout=15000)
    a, b, c = (Path(temp) / name for name in ("a", "b", "c"))
    phase(a, "write")
    exchange(page, a / "state.wal", b, False)
    phase(b, "browser")
    exchange(page, b / "export.wal", c, True)
    phase(c, "read")
    browser.close()
