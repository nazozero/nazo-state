import { open } from "./browser.js";
import { transfer } from "./wire.js";

onmessage = ({ data: port }) => {
    let db;
    // The hub issues one operation at a time, including checkpoint and close.
    port.onmessage = async ({ data: [method, ...args] }) => {
        try {
            if (method === "open") {
                const [name, durability] = args;
                db = await open(name, { encoding: "bytes", durability });
                port.postMessage([]);
            } else {
                const value = await db[method](...args);
                port.postMessage([value], transfer(value, method));
            }
        } catch (error) {
            port.postMessage([undefined, error.message]);
        } finally {
            if (!db || method === "close") self.close();
        }
    };
};
