use super::*;

/// Both native engines use std::time::Instant. Kevy accepts a remaining
/// duration; bracket its internal clock read by the public call's endpoints.
pub(super) struct Expirations {
    pub bounds: Vec<Option<(Instant, Instant)>>,
    pub max_uncertainty_ns: u64,
    pub armed: usize,
}

impl Expirations {
    pub fn arm(c: &Config, d: &Data, e: &Engine, start: Instant) -> Result<Self> {
        let mut bounds = vec![None; c.keys];
        let mut max_uncertainty_ns = 0;
        let mut armed = 0;
        for (i, key) in d.keys.iter().enumerate() {
            if mix(i as u64 ^ c.seed) % 100 >= c.ttl_percent { continue; }
            let spread = if c.spread_ms == 0 { 0 } else { mix(i as u64) % c.spread_ms };
            let deadline = start + Duration::from_millis(c.ttl_ms + spread);
            let hi = match e {
                Engine::Nazo(s) => {
                    if !s.set_expiration(key, Some(deadline)) { return Err("arm missing native key".into()); }
                    deadline
                }
                Engine::Kevy(s) => {
                    let before = Instant::now();
                    let remaining = deadline.checked_duration_since(before).ok_or("arming missed TTL origin")?;
                    if !s.expire(key, remaining).map_err(err)? { return Err("arm missing Kevy key".into()); }
                    deadline + before.elapsed()
                }
                Engine::Noop => deadline,
                _ => return Err("expiry bench requires embedded or noop".into())
            };
            max_uncertainty_ns = max_uncertainty_ns.max(hi.duration_since(deadline).as_nanos() as u64);
            bounds[i] = Some((deadline, hi));
            armed += 1;
        }
        Ok(Self { bounds, max_uncertainty_ns, armed })
    }
    pub fn validate(&self, k: usize, hit: bool, a: Instant, b: Instant) -> Result<()> {
        let legal = match self.bounds[k] {
            Some((_,hi)) if hit => a < hi,
            Some((lo,_)) => b >= lo,
            None => hit,
        };
        if legal { Ok(()) } else { Err(format!("TTL oracle violated for key {k}, hit={hit}")) }
    }
}

pub(super) fn observe(e: &Engine, key: &Key, test: impl FnOnce(Option<&[u8]>)->Result<bool>) -> Result<bool> {
    match e {
        Engine::Nazo(s) => s.read(key, |v| test(v.map(Vec::as_slice))),
        Engine::Kevy(s) => s.get_with(key, test).map_err(err)?,
        _ => Err("embedded read required".into())
    }
}

pub(super) fn read_expiry(e:&Engine, d:&Data, k:usize) -> Result<bool> {
    if let Engine::Noop=e {
        return Ok(d.expiry.get().unwrap().bounds[k].is_none_or(|(lo,_)| Instant::now()<lo));
    }
    observe(e,&d.keys[k],|v| match v {
        Some(bytes) if bytes != d.values[k] => Err("wrong full payload".into()),
        _ => Ok(v.is_some()),
    })
}

pub(super) fn renew(e:&Engine,key:&Key,ttl:Duration)->Result<()> {
    let changed = match e {
        Engine::Nazo(s) => s.set_expiration(key,Some(Instant::now()+ttl)),
        Engine::Kevy(s) => s.expire(key,ttl).map_err(err)?,
        Engine::Noop => true,
        _ => return Err("renewal requires embedded or noop".into())
    };
    if changed { Ok(()) } else { Err("renewed key missing".into()) }
}

pub(super) fn resident(e:&Engine) -> Option<usize> {
    match e { Engine::Nazo(s)=>Some(s.resident_len()), Engine::Kevy(s)=>Some(s.dbsize()), _=>None }
}

pub(super) fn key_index(random:u64,c:&Config)->usize {
    if random%100<c.hot_percent { 0 } else { (mix(random) as usize)%c.keys }
}

pub(super) fn final_hotwrite(e:&Engine,d:&Data,c:&Config,total:u64)->u64 {
    if matches!(e,Engine::Noop) { return 0; }
    // Each caller executes FIFO. The final winner must be the last completed
    // write on this key by *one* caller; no sequence between callers is assumed.
    let mut latest = vec![vec![0u64;c.keys];c.workers];
    for j in 0..total {
        let k=key_index(mix(j^c.seed), c);
        latest[j as usize % c.workers][k]=j+1;
    }
    d.keys.iter().enumerate().filter(|(i,key)| {
        let valid=observe(e,key,|v| {
            let Some(v)=v else { return Ok(false); };
            if v.len()!=d.values[*i].len() || v[8..]!=d.values[*i][8..] { return Ok(false); }
            let tag=u64::from_le_bytes(v[..8].try_into().unwrap());
            let touched=latest.iter().any(|x|x[*i]!=0);
            Ok(if touched { tag!=0 && latest.iter().any(|x|x[*i]==tag) } else { tag==0 })
        });
        !matches!(valid,Ok(true))
    }).count() as u64
}

pub(super) fn maintenance(e:&Engine,c:&Config)->Result<Value> {
    Ok(match e {
        Engine::Nazo(s) => { let t=s.sweep(c.shards); json!({"removed":t.removed,"examined_entries":t.examined,"shards":t.shards}) }
        Engine::Kevy(s) => {
            let t=s.tick();
            let mut notices=0;
            s.for_each_shard(|shard| notices+=shard.take_expired_keys().len());
            json!({"removed":t.expired,"sampled_ttl":t.sampled,"expired_notices_drained":notices})
        },
        Engine::Noop => Value::Null,
        _ => {e.maintain(c)?;Value::Null}
    })
}
