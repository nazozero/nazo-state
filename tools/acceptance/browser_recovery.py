"""Exchange ordinary WAL bytes between Chromium and real native test processes."""
import base64
import os
from pathlib import Path
import subprocess
import tempfile

if not __debug__:
    raise SystemExit("Acceptance checks require Python assertions. Disable optimization.")

from playwright.sync_api import expect, sync_playwright

SHARED = """async ([encoded, phase]) => {
    const { exchange } = await import("./browser-recovery.js");
    return new Uint8Array(await exchange({wal: Uint8Array.fromBase64(encoded), phase})).toBase64();
}"""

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


def exchange(page, source, dest, action, script):
    wal = base64.b64encode(source.read_bytes()).decode()
    result = page.evaluate(script, [wal, action])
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


def shared_reopen_after_failure(host, peer):
    # Only the original host fails. Keep its page and connection alive throughout.
    def fail_move(route):
        route.fulfill(content_type="text/javascript", body=route.fetch().text() + """
            FileSystemFileHandle.prototype.move = () => { throw Error("move failed"); };
        """)

    host.route("**/owner.js", fail_move, times=1)
    host.evaluate("""async () => {
        window.fault = await api.open("fenced");
        await fault.set("before", 1);
    }""")
    assert peer.evaluate("""async () => {
        const handle = await api.open("fenced");
        const failed = await handle.checkpoint().then(() => false, e => e.message === "move failed");
        const fenced = await handle.get("before").then(() => false, () => true);
        const closed = await handle.close().then(() => false, () => true);
        return failed && fenced && closed;
    }""")
    assert peer.evaluate("""async () => {
        window.fault = await api.open("fenced");
        await fault.set("after", 2);
        return await fault.get("before") === 1;
    }""")
    assert host.evaluate("fault.get('after')") == 2
    host.evaluate("fault.close()")
    peer.evaluate("fault.close()")


def lost_replies(host, peer):
    # Stop one host with a committed write and a read awaiting replies.
    # Separate databases let both requests reach their single-flight owners.
    def hold_reply(route):
        source = route.fetch().text().replace(
            "port.postMessage([value], transfer(value, method));",
            """if (method === "set" || method === "mget")
                   new BroadcastChannel("held").postMessage(method);
               else port.postMessage([value], transfer(value, method));""")
        route.fulfill(content_type="text/javascript", body=source)

    host.route("**/owner.js", hold_reply, times=2)
    host.evaluate("""async () => {
        addEventListener("pagehide", e => e.stopImmediatePropagation(), true);
        window.writer = await api.open("lost", {encoding: "bytes", durability: "sync"});
        window.source = await api.open("retry", {encoding: "bytes", durability: "sync"});
        await source.mset([key, Uint8Array.of(7)]);
    }""")
    peer.evaluate("""async () => {
        window.held = new Set();
        const signal = new BroadcastChannel("held");
        signal.onmessage = e => { held.add(e.data); if (held.size === 2) signal.close(); };
        window.batch = await api.open("retry", {encoding: "bytes", durability: "sync"});
        window.rows = batch.mget([key, key]);
        window.reader = await api.open("lost", {encoding: "bytes", durability: "sync"});
        window.changes = 0;
        await reader.watch(key, 1, () => changes++, false);
        const bytes = new Uint8Array(1 << 20);
        bytes[50] = 42;
        window.result = reader.set(key, bytes.subarray(50, 51)).then(() => "", e => e.message);
    }""")
    peer.wait_for_function("held.size === 2")
    host.close()
    assert peer.evaluate("result") == "Database owner disconnected"
    assert peer.evaluate("rows.then(values => values.map(v => [...v]))") == [[7], [7]]
    assert peer.evaluate("async () => [...await reader.get(key)]") == [42]
    assert peer.evaluate("changes") == 1
    peer.evaluate("Promise.all([reader.close(), batch.close()])")


def shared_pages(browser, arch):
    context = browser.new_context()
    if arch == "wasm32":
        context.route("http://127.0.0.1:8789/browser.js", simulate_no_memory64)
    pages = [context.new_page() for _ in range(3)]
    for page in pages:
        page.goto("http://127.0.0.1:8789/")
        page.evaluate("""async () => {
            window.api = await import("./index.js");
            window.key = api.utf8.encode("stream");
            window.group = api.utf8.encode("group");
            window.db = await api.open("shared");
        }""")
    a, b, c = pages
    shared_reopen_after_failure(a, b)
    # Fill the port in one JS turn. Close must drain admitted writes even at capacity.
    assert a.evaluate("""async () => {
        const {maxPending, busy} = await import("./wire.js");
        const h = await api.open("shared");
        const batch = Array.from({length:maxPending}, () => h.get("missing"));
        const refused = h.set("excess", 1).then(() => false, e => e.message === busy);
        await Promise.all([...batch, h.close()]);
        return await refused && await db.get("excess") === undefined;
    }""")
    # A slow subscriber must not cause a partial broadcast to earlier clients.
    a.evaluate("""async () => {
        window.received = [];
        window.off = await db.subscribe("burst", value => received.push(value));
    }""")
    b.evaluate("""async () => {
        const {maxPending} = await import("./wire.js");
        window.hits = 0;
        window.stops = await Promise.all(Array.from({length:maxPending},
            () => db.subscribe("burst", () => hits++)));
        window.extra = await db.subscribe("burst", () => hits++);
    }""")
    assert c.evaluate("""async () => {
        const {busy} = await import("./wire.js");
        return db.publish("burst", 0).then(() => false, e => e.message === busy);
    }""")
    b.evaluate("extra()")
    assert c.evaluate("db.publish('burst', 1)") == b.evaluate("stops.length + 1")
    b.wait_for_function("hits === stops.length")
    # Finish a short batch and then use the entire window again.
    b.evaluate("""async () => {
        const off = await db.subscribe("single", () => {});
        await db.publish("single", 0);
        await off();
    }""")
    c.wait_for_function("""async () => {
        try { return await db.publish("burst", 2) > 0; }
        catch (error) {
            if (error.message !== "Shared database busy") throw error;
            return false;
        }
    }""")
    b.wait_for_function("hits === stops.length * 2")
    b.evaluate("Promise.all(stops.map(stop => stop()))")
    a.evaluate("off()")
    assert a.evaluate("received") == [1, 2]
    assert b.evaluate("""async () => {
        const [raw, text] = await Promise.all([
            api.open("shared", { encoding: "bytes" }), api.open("shared", { encoding: "utf8" })
        ]);
        await text.set("临时", "value");
        const value = await raw.get(api.utf8.encode("临时"));
        await Promise.all([text.close(), raw.close()]);
        return api.utf8.decode(value) === "value";
    }""")
    assert a.evaluate("""async () => {
        try { await api.open("shared", {durability: "sync"}); }
        catch (error) { return error.message.includes("durability"); }
    }""")
    b.evaluate("""async () => {
        window.messages = [];
        window.stop = await db.subscribe("news", msg => messages.push(msg.id));
    }""")
    assert a.evaluate("db.publish('news', { id: 1 })") == 1
    b.wait_for_function("messages.length === 1")
    assert b.evaluate("messages") == [1]
    assert c.evaluate("""async () => {
        const other = await api.open("other");
        await other.set("isolated", true);
        const count = await other.publish("news", {id: 2});
        await other.close();
        return count === 0 && await db.get("isolated") === undefined;
    }""")
    for i, page in enumerate(pages):
        page.evaluate("""i => {
            window.writes = Promise.all(Array.from({ length: 64 }, (_, j) => {
                const id = i * 64 + j;
                return Promise.all([db.set(String(id), {id}), db.xadd(key, [group, Uint8Array.of(id)])]);
            }));
        }""", i)
    a.evaluate("db.checkpoint()")
    for page in pages:
        page.evaluate("writes.then(() => true)")
    assert b.evaluate("""async () => {
        const rows = await db.xrange(key, "-", "+");
        const values = await Promise.all(Array.from({length:192}, (_, i) => db.get(String(i))));
        return rows.length === 192 && new Set(rows.map(r => r[1][1][0])).size === 192 &&
            values.every((v, i) => v.id === i);
    }""")
    a.evaluate("db.xgroup_create(key, group, '0', false)")
    first = b.evaluate("db.xreadgroup(key, group, key, '>', 1).then(rows => rows[0][0])")
    assert c.evaluate("db.xpending_count(key, group)") == 1
    # Simulate page loss without the normal pagehide notification.
    lost_replies(a, b)
    assert c.evaluate("db.xlen(key)") == 192
    assert c.evaluate("id => db.xack(key, group, [id])", first) == 1
    assert b.evaluate("db.xpending_count(key, group)") == 0
    assert c.evaluate("db.publish('news', {id: 3})") == 1
    b.wait_for_function("messages.length === 2")
    b.evaluate("stop()")
    assert c.evaluate("db.publish('news', {id: 4})") == 0
    c.evaluate("async () => { await db.subscribe('news', () => {}); }")
    assert b.evaluate("db.publish('news', {id: 5})") == 1
    c.close()
    assert b.evaluate("db.publish('news', {id: 6})") == 0
    assert b.evaluate("db.delete('0')")
    b.evaluate("db.close()")
    assert b.evaluate("""async () => {
        const reopened = await api.open("shared");
        const ok = await reopened.get("0") === undefined && (await reopened.get("191")).id === 191 &&
            await reopened.xlen(key) === 192 && await reopened.xpending_count(key, group) === 0;
        await reopened.close();
        return ok;
    }""")
    context.close()
    print(f"{arch}: three pages, 192 keys and stream entries, owner exit and reopen", flush=True)


with sync_playwright() as api, tempfile.TemporaryDirectory() as temp:
    browser = api.chromium.launch(channel="chrome")
    pages = {arch: open_page(browser, arch) for arch in ("wasm64", "wasm32")}
    for arch in pages:
        shared_pages(browser, arch)
    for label, script in (("direct", EXCHANGE), ("shared", SHARED)):
        for arch, other in (("wasm32", "wasm64"), ("wasm64", "wasm32")):
            print(f"{label}: native -> {arch} -> {other} -> native -> {arch} -> native", flush=True)
            a, relay, b, c = (Path(temp) / f"{label}-{arch}-{name}" for name in ("a", "relay", "b", "c"))
            phase(a, "write")
            exchange(pages[arch], a / "state.wal", relay, "checkpoint", script)
            exchange(pages[other], relay / "state.wal", b, "relay", script)
            phase(b, "browser")
            exchange(pages[arch], b / "export.wal", c, "ack", script)
            phase(c, "read")
    browser.close()
