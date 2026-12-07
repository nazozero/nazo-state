
const tbl = Uint32Array.from({length:256}, (_,x) => {
  let v = x;
  for (let i=0; i<8; i++) v = (v>>>1) ^ ((v & 1) ? 0xEDB88320 : 0);
  return v >>> 0;
});
function crc(bytes, seed) {
  let c = ~seed;
  for (const v of bytes) c = tbl[(c ^ v) & 255] ^ (c >>> 8);
  return (~c) >>> 0;
}
if (crc(Uint8Array.from([49,50,51,52,53,54,55,56,57]),0) !== 0xcbf43926) throw Error("CRC self-check");
function writeSeededCRC(h, id) {
  new DataView(h.buffer).setUint32(40, crc(h.subarray(0,40),id),true);
}
function legacy(h, generation, id) {
  const x = new DataView(h.buffer);
  const c = new Uint8Array(45);
  const y = new DataView(c.buffer);
  y.setBigUint64(0,generation,true);
  y.setBigUint64(8,x.getBigUint64(8,true),true);
  y.setBigUint64(16,x.getBigUint64(16,true),true);
  y.setBigUint64(24,~x.getBigUint64(16,true),true);
  y.setUint32(32,x.getUint32(32,true),true);
  y.setUint32(36,x.getUint32(36,true),true);
  writeSeededCRC(c,id);
  c[44]=0xa5;
  return c.every((v,i)=>v===h[i]) && x.getBigUint64(8,true)!==0n;
}
function candidate(h, generation, id) {
  const x = new DataView(h.buffer);
  return h[44]===0xa5 && x.getBigUint64(0,true)===generation &&
    x.getBigUint64(8,true)!==0n &&
    x.getBigUint64(24,true)===BigInt.asUintN(64,~x.getBigUint64(16,true)) &&
    x.getUint32(40,true)===crc(h.subarray(0,40),id);
}
let checked=0, allowed=0;
function agree(h,g,id) {
  const a=legacy(h,g,id), b=candidate(h,g,id);
  if (a!==b) throw Error("acceptance disagreement");
  checked++;
  allowed+=Number(a);
}
const words=[0n, 1n, 0x0102030405060708n, (1n<<63n), (1n<<64n)-1n];
for(let id=0;id<9;id++) {
  for(let w=0;w<words.length;w++) {
    const h=new Uint8Array(45), d=new DataView(h.buffer);
    const g=words[w], n=words[(w+2)%words.length];
    d.setBigUint64(0,g,true);
    d.setBigUint64(8,words[(w+1)%words.length],true);
    d.setBigUint64(16,n,true);
    d.setBigUint64(24,~n,true);
    d.setUint32(32,0x91a4204f,true);
    d.setUint32(36,0xfedcba98,true);
    writeSeededCRC(h,id);
    h[44]=0xa5;
    for(let o=0;o<45;o++) for(let v=0;v<256;v++) {
      const m=h.slice();m[o]=v;
      agree(m,g,id);
      writeSeededCRC(m,id);
      agree(m,g,id);
    }
    for(let other=0;other<9;other++)agree(h,g,other);
  }
}
const result={domain_ids:9,word_profiles:words.length,header_bytes:45,validity_checks:checked,both_accepted:allowed,both_rejected:checked-allowed,disagreements:0};
console.log(JSON.stringify(result));
