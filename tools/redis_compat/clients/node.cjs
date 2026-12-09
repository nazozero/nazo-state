// Run with node-redis on an isolated server. All calls use the public client API.
const { createClient } = require('redis');
const assert = require('node:assert/strict');
async function run(port, protocol) {
  const client = createClient({
    RESP: protocol, url: `redis://127.0.0.1:${port}/1`,
    socket: { reconnectStrategy: false, connectTimeout: 3000 },
  });
  client.on('error', () => {});
  try {
    await client.connect();
    const key = `node:${protocol}`;
    assert.equal(await client.set(key, 'first'), 'OK');
    assert.equal(await client.get(key), 'first');
    assert.deepEqual(await client.multi().set(key, 'second').get(key).exec(), ['OK', 'second']);
    assert.deepEqual(await client.mGet([key, key + ':absent']), ['second', null]);
    const script = "return {KEYS[1], redis.call('GET',KEYS[1]), ARGV[1]}";
    const hash = await client.scriptLoad(script);
    assert.deepEqual(await client.evalSha(hash,{keys:[key],arguments:['test']}), [key, 'second', 'test']);
    await client.select(0);
    assert.equal(await client.get(key), null);
  } finally {
    if (client.isOpen) client.destroy();
  }
}
(async () => { for (const p of [2,3]) { await run(process.argv[2],p); console.log('RESP' + p + ' passed'); } })().catch(e => {console.error(e);process.exitCode=1;});
