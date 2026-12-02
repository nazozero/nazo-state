// Deterministic logical crash model. Two homes, each with two independently locked keys.
// Local A: op 0 -> key 0, op 1 -> key 1, op 4 -> key 0 after ACK(0).
// Local B: op 2 -> key 2, op 5 -> key 3. Join op 3 reads keys 0,2 and writes only key 3.
const N: usize = 7; // op 6 is an independent caller targeting the same key as op 5
const JOIN: usize = 3;
const KEY: [usize; N] = [0, 1, 2, 3, 0, 3, 3];
const LEN: usize = 8;
type Values = [u16; 4];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Phase { #[default] New, Queued, Written, Stable, Installed, Ack, Failed }
#[derive(Clone, Copy, Default, Debug)]
struct Frame { id: u8, cut: [u8; 2], value: u16 }

fn crc(bytes: &[u8]) -> u32 {
    let mut c = !0_u32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 { c = (c >> 1) ^ (0xedb88320 & 0_u32.wrapping_sub(c & 1)); }
    }
    !c
}
fn encode(r: Frame) -> [u8; LEN] {
    assert!(r.cut.iter().all(|&v| v < 16));
    let [lo, hi] = r.value.to_le_bytes();
    let body = [r.id, r.cut[0] | r.cut[1] << 4, lo, hi];
    let mut bytes = [0; LEN];
    bytes[..4].copy_from_slice(&body);
    bytes[4..].copy_from_slice(&crc(&body).to_le_bytes());
    bytes
}
fn parse(bytes: &[u8]) -> Result<Vec<Frame>, &'static str> {
    // Fixed frame length in this model; a short terminal remainder is a torn append.
    bytes.chunks_exact(LEN).map(|b| {
        if b[4..] != crc(&b[..4]).to_le_bytes() { return Err("bad CRC"); }
        if usize::from(b[0]) >= N { return Err("bad op"); }
        Ok(Frame {id:b[0], cut:[b[1] & 15,b[1] >> 4], value:u16::from_le_bytes([b[2],b[3]])})
    }).collect()
}
fn value(id: usize, s: &Values) -> u16 {
    if id == JOIN { 10*s[0] + s[2] + 90 } else { 2*s[KEY[id]] + 1 + id as u16 }
}
fn recover(files: &[Vec<u8>; 3]) -> Result<Values, &'static str> {
    let homes = [parse(&files[0])?, parse(&files[1])?];
    let mut at = [0;2];
    let mut s = Values::default();
    let mut replay = |h:usize, end:usize, s:&mut Values| -> Result<(), &'static str> {
        if end > homes[h].len() || end < at[h] { return Err("cut out of range"); }
        for r in &homes[h][at[h]..end] {
            if r.id as usize == JOIN || KEY[r.id as usize]/2 != h { return Err("wrong home"); }
            s[KEY[r.id as usize]] = r.value;
        }
        at[h] = end;
        Ok(())
    };
    for j in parse(&files[2])? {
        if j.id != JOIN as u8 { return Err("not a join"); }
        for h in 0..2 { replay(h, j.cut[h] as usize, &mut s)?; }
        s[KEY[JOIN]] = j.value;
    }
    for h in 0..2 { replay(h, homes[h].len(), &mut s)?; }
    Ok(s)
}
#[derive(Clone, Default)]
struct Model {
    phase: [Phase; N], admission: Vec<usize>, frames: [Frame; N],
    files: [Vec<usize>; 3], stable: [usize; 3], unpublished: [usize; 2],
    public: Values, sealed: bool, poisoned: bool,
}
impl Model {
    fn holder(&self, key:usize) -> bool {
        self.phase.iter().enumerate().any(|(i,p)| KEY[i]==key &&
            matches!(p, Phase::Queued | Phase::Written | Phase::Stable))
    }
    fn admit(&mut self, id:usize) -> bool {
        assert_ne!(id, JOIN);
        if self.phase[id]!=Phase::New || self.poisoned || self.sealed || self.holder(KEY[id]) ||
            (id==4 && self.phase[0]!=Phase::Ack) { return false; }
        let h=KEY[id]/2;
        self.frames[id]=Frame{id:id as u8, value:value(id,&self.public), cut:[0,0]};
        self.phase[id]=Phase::Queued;
        self.admission.push(id);
        self.unpublished[h]+=1;
        true
    }
    fn drain(&mut self, h:usize) -> usize {
        assert!(!self.poisoned && self.files[h].len()==self.stable[h]);
        let mut count=0;
        for &id in &self.admission {
            if KEY[id]/2==h && self.phase[id]==Phase::Queued {
                self.files[h].push(id);
                self.phase[id]=Phase::Written;
                count+=1;
            }
        }
        assert!(count>0);
        count
    }
    fn finish_sync(&mut self, file:usize, ok:bool) {
        let end=self.files[file].len();
        assert!(end>self.stable[file]);
        for &id in &self.files[file][self.stable[file]..end] {
            assert_eq!(self.phase[id],Phase::Written);
            self.phase[id]=if ok {Phase::Stable} else {Phase::Failed};
        }
        if ok {self.stable[file]=end;} else {self.poisoned=true;}
    }
    fn install(&mut self, id:usize) {
        assert_eq!(self.phase[id],Phase::Stable);
        self.public[KEY[id]]=self.frames[id].value;
        self.phase[id]=Phase::Installed;
        if id==JOIN {self.sealed=false;} else {self.unpublished[KEY[id]/2]-=1;}
    }
    fn ack(&mut self, id:usize) -> u16 {
        assert!(!self.poisoned);
        assert_eq!(self.phase[id],Phase::Installed);
        self.phase[id]=Phase::Ack;
        self.frames[id].value
    }
    fn begin_join(&mut self) -> bool {
        assert!(self.sealed);
        if self.poisoned || self.unpublished!=[0,0] || self.phase[JOIN]!=Phase::New { return false; }
        assert_eq!(self.stable[..2],[self.files[0].len(),self.files[1].len()]);
        self.frames[JOIN]=Frame{id:JOIN as u8,value:value(JOIN,&self.public),
            cut:[self.stable[0] as u8,self.stable[1] as u8]};
        self.admission.push(JOIN);
        self.files[2].push(JOIN);
        self.phase[JOIN]=Phase::Written;
        true
    }
}
#[derive(Default)]
struct Counts { snapshots:usize, prefixes:usize, torn:usize, errors:usize }
fn inspect(m:&Model,c:&mut Counts) {
    c.snapshots+=1;
    let encoded:[Vec<u8>;3]=std::array::from_fn(|f|
        m.files[f].iter().flat_map(|&id| encode(m.frames[id])).collect());
    for a in m.stable[0]*LEN..=encoded[0].len() {
        for b in m.stable[1]*LEN..=encoded[1].len() {
            for j in m.stable[2]*LEN..=encoded[2].len() {
                let ends=[a,b,j];
                let mut included=[false;N];
                for f in 0..3 {for &id in &m.files[f][..ends[f]/LEN] {included[id]=true;}}
                let mut oracle=Values::default();
                for &id in &m.admission {
                    assert!(m.phase[id]!=Phase::Ack || included[id]);
                    if included[id] {
                        let v=value(id,&oracle);
                        assert_eq!(v,m.frames[id].value); // independent logical read-set oracle
                        oracle[KEY[id]]=v;
                    }
                }
                let media=std::array::from_fn(|f| encoded[f][..ends[f]].to_vec());
                assert_eq!(recover(&media),Ok(oracle));
                c.prefixes+=1;
                c.torn+=usize::from(ends.iter().any(|v| v%LEN!=0));
                c.errors+=usize::from(m.poisoned);
            }
        }
    }
}
fn run(order:[usize;2],fail:bool,c:&mut Counts) {
    let mut m=Model::default();
    for id in order {assert!(m.admit(id)); inspect(&m,c);}
    assert!(m.holder(0));
    assert!(!m.admit(4)); // ordered successor plus held key
    assert_eq!(m.drain(0),2); inspect(&m,c);
    assert!(m.admit(2)); assert_eq!(m.drain(1),1); inspect(&m,c);
    m.sealed=true;
    assert!(!m.begin_join()); assert!(!m.admit(5));
    m.finish_sync(1,true); inspect(&m,c);
    m.install(2); assert_eq!(m.ack(2),3); inspect(&m,c);
    assert_eq!(m.phase[0],Phase::Written); // B ACKed while A's two-frame batch was unconfirmed
    if fail {
        m.finish_sync(0,false); inspect(&m,c);
        assert!(!m.begin_join() && !m.admit(4) && m.phase[3]==Phase::New); return;
    }
    m.finish_sync(0,true); inspect(&m,c);
    assert!(!m.begin_join()); // durable bytes but stale resident values
    m.install(order[0]); inspect(&m,c);
    assert!(!m.begin_join());
    m.install(order[1]); inspect(&m,c);
    assert!(m.phase[0]==Phase::Installed && m.phase[1]==Phase::Installed);
    assert!(m.begin_join()); inspect(&m,c); // local ACK delivery is not a precondition
    assert_eq!(m.frames[JOIN].cut,[2,1]);
    assert!(!m.admit(5)); // join holds both domains until resident install
    m.finish_sync(2,true); inspect(&m,c); m.install(JOIN); inspect(&m,c);
    assert_eq!(m.ack(JOIN),103); // read key 0=1 and key 2=3, return and write only key 3
    assert!(!m.admit(4)); // key is free now; same client's predecessor still lacks ACK
    m.ack(0); m.ack(1);
    assert!(m.admit(4)); assert!(m.admit(5));
    assert_eq!(m.drain(0),1); assert_eq!(m.drain(1),1); inspect(&m,c);
    for (f,id) in [(0,4),(1,5)] {
        m.finish_sync(f,true); inspect(&m,c); m.install(id); m.ack(id); inspect(&m,c);
    }
    assert_eq!(m.public,[7,2,3,212]);
}
fn main() {
    let mut c=Counts::default();
    for order in [[0,1],[1,0]] { for fail in [false,true] {run(order,fail,&mut c);} }
    // An enqueued local EOF is not a durable cut; no local bytes need survive.
    let premature=Frame{id:JOIN as u8,cut:[1,0],value:90};
    assert_eq!(recover(&[vec![],vec![],encode(premature).to_vec()]), Err("cut out of range"));
    let mut bad=encode(premature); bad[3]^=0x80;
    assert_eq!(parse(&bad).unwrap_err(),"bad CRC");
    // Isolate same-key exclusion from the service's after-ACK admission rule.
    let mut m=Model::default();
    assert!(m.admit(5)); assert!(m.holder(3) && !m.holder(2) && !m.admit(6));
    assert!(m.admit(2)); assert_eq!(m.drain(1),2);
    assert!(m.holder(3)); m.finish_sync(1,true); assert!(m.holder(3));
    assert!(!m.admit(6)); m.install(5); assert!(!m.holder(3) && m.admit(6));
    println!("schedules=4 snapshots={} byte_prefix_observations={} torn_observations={} poisoned_observations={}",
        c.snapshots,c.prefixes,c.torn,c.errors);
    println!("local_batch=2_independent_keys_one_domain_one_sync; independent_B_ACK=present; join_cut=2,1; join_read_keys=0,2; join_write_key=3; join_return=103");
    println!("stale_install_and_queued_EOF=blocked; complete_bad_CRC=rejected; service_after_ACK_and_EIO_suffix=checked; same_key_guard_until_install=checked");
}
