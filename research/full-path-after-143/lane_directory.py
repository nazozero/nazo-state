"""Lane-directory ablation. Run with current flat HEAD and output directory on an ordinary Linux disk."""
import csv
import importlib.util
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

SRC,OUT=map(lambda p: Path(p).resolve(),sys.argv[1:3])
OUT.mkdir(parents=True,exist_ok=True)
CORES=",".join(map(str,sorted(os.sched_getaffinity(0))[:2]))
DECL = r"""type LaneSlot = std::sync::OnceLock<Box<Lane>>;
type LanePage = std::sync::OnceLock<Box<[LaneSlot]>>;

#[derive(Default)]
pub(super) struct Lanes {
    pages: Box<[LanePage]>,
    shift: u32,
}

impl Lanes {
    pub(super) fn new(shards: usize) -> Self {
        // Balance the permanent directory and the first populated page.
        // A power-of-two page keeps routes a shift and a mask.
        let mut width = 1usize;
        while width < shards
            && (shards / width / 2) * size_of::<LanePage>() > width * size_of::<LaneSlot>()
        {
            width *= 2;
        }
        Self {
            pages: (0..shards / width).map(|_| LanePage::new()).collect(),
            shift: width.trailing_zeros(),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    fn get(&self, id: usize) -> Option<&Lane> {
        let page = self.pages[id >> self.shift].get()?;
        page[id & (page.len() - 1)].get().map(Box::as_ref)
    }

    fn ensure(&self, id: usize) -> &Lane {
        let width = 1usize << self.shift;
        let page = self.pages[id >> self.shift]
            .get_or_init(|| (0..width).map(|_| LaneSlot::new()).collect());
        page[id & (width - 1)].get_or_init(|| Box::new(Lane::new()))
    }
}

"""
LAYOUT=r"""
use nazo_state::{WriteStore,DurableStore};
use std::{env,fs,path::Path};
fn pss()->usize {fs::read_to_string("/proc/self/smaps_rollup").unwrap().lines()
    .find_map(|l|l.strip_prefix("Pss:")).unwrap().trim().split_whitespace().next().unwrap().parse().unwrap()}
fn main(){
    let a:Vec<_>=env::args().collect();let p=Path::new(&a[1]);let n:usize=a[2].parse().unwrap();
    drop(WriteStore::open_with_shards(p,1).unwrap());let before=pss();
    let db=DurableStore::open_with_shards(p,n).unwrap();let idle=pss();
    let ids:Vec<_>=match a[3].as_str() {
        "idle"=>vec![],"one"=>vec![0],"near"=>(0..n.min(16)).collect(),
        "spread"=>(0..n.min(16)).map(|i|i*(n/16).max(1)).collect(),
        "striped"=>(0..n).step_by((n as f64).sqrt().round().max(1.0) as usize).collect(),
        "all"=>(0..n).collect(),_=>panic!()
    };
    for id in &ids {db.study_init_lane(*id);}
    let (slots,lanes)=db.study_lane_bytes();
    println!("{},{},{},{},{},{},{},{}",a[2],a[3],ids.len(),slots,lanes,before,idle,pss());
}
"""
FLAT=r"""
impl<const SYNC:bool> PersistentStore<SYNC>{
    pub fn study_init_lane(&self,id:usize){self.put_lanes[id].get_or_init(||Box::new(Lane::new()));}
    pub fn study_lane_bytes(&self)->(usize,usize){
        (size_of_val(&*self.put_lanes),self.put_lanes.iter().filter(|p|p.get().is_some()).count()*size_of::<Lane>())
    }
}
"""
PAGED=r"""
impl<const SYNC:bool> PersistentStore<SYNC>{
    pub fn study_init_lane(&self,id:usize){self.put_lanes.ensure(id);}
    pub fn study_lane_bytes(&self)->(usize,usize){
        let mut bytes=size_of_val(&*self.put_lanes.pages);let mut lanes=0;
        for slots in self.put_lanes.pages.iter().filter_map(|p|p.get()){
            bytes+=size_of_val(&**slots);
            lanes+=slots.iter().filter(|s|s.get().is_some()).count()*size_of::<Lane>();
        }
        (bytes,lanes)
    }
}
"""
def change(durable,overlap):
    src=durable.read_text()
    assert "Box<[std::sync::OnceLock<Box<overlap::Lane>>]>" in src
    src=src.replace("Box<[std::sync::OnceLock<Box<overlap::Lane>>]>","overlap::Lanes").replace("put_lanes: Box::default()","put_lanes: Default::default()")
    src,n=re.subn(r"put_lanes: \(0\.\.if overlap.*?\.collect\(\),","put_lanes: overlap::Lanes::new(if overlap { shards } else { 0 }),",src,count=1,flags=re.S)
    assert n==1;durable.write_text(src)
    src=overlap.read_text().replace("pub(super) struct Lane {",DECL+"pub(super) struct Lane {")
    before="let slot = &self.put_lanes[id];";assert src.count(before)==1
    src=src.replace(before,"let slot = self.put_lanes.get(id);")
    src=re.sub(r"\bslot\s*\.\s*get\(\)\s*\.\s*is_some_and","slot.is_some_and",src)
    src=src.replace("slot.get_or_init(|| Box::new(Lane::new()))","self.put_lanes.ensure(id)")
    src=src.replace("self.put_lanes[id].get_or_init(|| Box::new(Lane::new()))","self.put_lanes.ensure(id)")
    overlap.write_text(src)

def build(root,arm,archive):
    d=root/arm;d.mkdir()
    for f in ["Cargo.toml","Cargo.lock","rust-toolchain.toml"]:shutil.copy(SRC/f,d/f)
    for folder in ["src","crates"]:shutil.copytree(SRC/folder,d/folder)
    durable=d/"src/durable.rs";overlap=d/"src/durable/overlap.rs"
    if arm=="P":change(durable,overlap)
    with overlap.open("a") as out:
        out.write("\nuse std::mem::size_of_val;\n")
        out.write(FLAT if arm=="F" else PAGED)
        out.write("impl<const SYNC:bool> PersistentStore<SYNC>{pub fn study_shard(&self,k:&[u8])->usize {self.inner.write_route(k).1}}\n")
    examples=d/"crates/nazo-state-server/examples";examples.mkdir(exist_ok=True)
    code=archive.read("overlap/consumers/groups.rs").decode()
    code=code.replace("Path::new(&a[1]),64,FixedClock","Path::new(&a[1]),env::var(\"GROUP_SHARDS\").unwrap().parse().unwrap(),FixedClock")
    cpu="fn procns()->u64{let mut t=std::mem::MaybeUninit::uninit();assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID,t.as_mut_ptr())},0);let t=unsafe{t.assume_init()};t.tv_sec as u64*1000000000+t.tv_nsec as u64}\n"
    code=code.replace("fn main(){",cpu+"fn main(){")
    code=code.replace("let begin=Barrier::new(n);","let cpu_start=procns();let begin=Barrier::new(n);")
    code=code.replace("let last=keys.iter()", 'std::fs::write(env::var("GROUP_CPU").unwrap(),(procns()-cpu_start).to_string()).unwrap();let last=keys.iter()')
    assert "procns()-cpu_start" in code and 'var("GROUP_SHARDS")' in code
    (examples/"groups.rs").write_text(code)
    (examples/"layout.rs").write_text(LAYOUT)
    target=root/"target"
    subprocess.run(["cargo","build","--locked","--release","-p","nazo-state-server","--example","groups","--example","layout"],
                   cwd=d,env={**os.environ,"CARGO_TARGET_DIR":str(target)},check=True)
    for name in ["groups","layout"]:shutil.copy(target/"release/examples"/name,root/(arm+name))

with tempfile.TemporaryDirectory(dir=OUT) as temp:
    root=Path(temp)
    with zipfile.ZipFile(SRC/"research/full-path-after-142/receipts.zip") as a:
        for name in ["overlap/windows.py","overlap/consumers/flush_trace.c"]:
            (root/Path(name).name).write_bytes(a.read(name))
        for arm in "FP": build(root,arm,a)
    subprocess.run(["cc","-O2","-shared","-fPIC",root/"flush_trace.c","-o",root/"trace.so"],check=True)
    spec=importlib.util.spec_from_file_location("lane_windows",root/"windows.py")
    win=importlib.util.module_from_spec(spec);spec.loader.exec_module(win)
    with (OUT/"lane-memory.csv").open("w",newline="") as f:
        w=csv.writer(f);w.writerow("arm shards touched addresses slot_bytes heap_lane_bytes before_pss_kib idle_pss_kib used_pss_kib".split())
        for n in [64,1024,65536]:
            for mode in ["idle","one","near","spread","striped","all"]:
                for arm in "FP":
                    with tempfile.TemporaryDirectory(dir=root) as d:
                        line=subprocess.check_output([root/(arm+"layout"),d,str(n),mode],text=True)
                        w.writerow([arm,*line.strip().split(",")]);f.flush()
    with (OUT/"lane-time.csv").open("w",newline="") as f:
        w=csv.writer(f);w.writerow("round arm shards mode threads width calls syncs rate p99_us inner_cpu_ns_per_call".split())
        shapes=[(64,"hot",1),(64,"hot",4),(64,"two-hot",8),(64,"same-shard",4),
                (1024,"hot",1),(65536,"hot",1),(65536,"hot",4)]
        for i in range(6):
            for n,mode,threads in shapes[::1 if i%2==0 else -1]:
                for arm in ("FP" if i%2==0 else "PF"):
                    os.environ["GROUP_SHARDS"]=str(n);os.environ["GROUP_CPU"]=str(root/"cpu")
                    width=16384;calls=768//threads
                    row=win.run(str(root/(arm+"groups")),root,str(root/"trace.so"),CORES,mode,threads,width,calls)
                    cpu=int((root/"cpu").read_text())/(threads*calls)
                    w.writerow([i,arm,n,mode,threads,width,calls,*row[:3],cpu]);f.flush()
