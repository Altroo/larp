"""Replay the FSR dispatch bookkeeping from two Git revisions with observable host stubs."""
from pathlib import Path
import os
import subprocess
import sys
import tempfile

BASE, HEAD = sys.argv[1:3]
FILE = "crates/larp-gpu/src/fsr.rs"

def section(text, start, finish):
    left = text.index(start)
    return text[left:text.index(finish, left)]

def variant(name, revision):
    source = subprocess.check_output(["git", "show", f"{revision}:{FILE}"], text=True, encoding="utf-8")
    constants = section(source, "const RESOURCE_COUNT:" if "const RESOURCE_COUNT:" in source else "const OUTPUT:", "/// " + chr(96) + "FFX_UPSCALE_ENABLE")
    setup = section(source, "        let named = title.resources", "        let mut result = None;")
    states = section(source, "            for (i, resource) in d.resources", "            crate::cardzones::own(list, card_name")
    restore = section(source[source.index("                    missing = ?missing,"):], "        for &(i, from, to)", "        let Some(result)")
    return ("mod " + name + " {\nuse super::*;\n" + constants
        + section(source, "fn legacy_state(", "fn once_failed(")
        + "\n#[inline(never)] pub fn run(list: &List, title: Title) {\n" + setup
        + "\nif missing.is_empty() { let mut d=title;\n" + states
        + "\n for (i,r) in d.resources.iter().enumerate(){list.event(4,i,r.resource as u32,r.state);} }"
        + "\nelse {for &i in missing.iter(){list.event(5,i,0,0);} }\n" + restore + "}\n}\n")

COMMON = r'''
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::RefCell;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool,AtomicUsize,Ordering::Relaxed};
use std::time::Instant;
type This = *mut u8;
#[derive(Clone, Copy)] struct Res {resource: This,state: u32}
#[derive(Clone, Copy)] struct Title {resources: [Res;7]}
struct List { trace: Option<RefCell<Vec<(u8,usize,u32,u32)>>> }
impl List {
    #[inline] fn event(&self, k:u8, slot:usize, a:u32, b:u32) {
        if let Some(v)=&self.trace {v.borrow_mut().push((k,slot,a,b));}
        else {black_box((k,slot,a,b));}
    }
}
mod ffx {
    use super::*;
    pub const STATE_UNORDERED_ACCESS:u32=2;pub const STATE_COMPUTE_READ:u32=4;
    pub type Resource=Res;
    impl Res {pub const NONE:Self=Self{resource:std::ptr::null_mut(),state:0};}
    pub fn resource(h:&usize,state:u32)->Res{Res{resource:*h as This,state}}
}
mod resource {
    use super::*;
    pub fn host_side(r:This)->Option<()> {(r as usize & 16 != 0).then_some(())}
}
mod dlss {
    use super::*;
    const HANDLES:[usize;8]=[0,1,2,3,4,5,6,7];
    fn resolve(list:&List,r:This,kind:u8)->Option<&'static usize>{
        let id=r as usize;list.event(kind,id,0,0);
        (id & 32 != 0).then(||&HANDLES[id&7])
    }
    pub fn input_resource(list:&List,r:This)->Option<&'static usize>{resolve(list,r,2)}
    pub fn output_resource(list:&List,r:This)->Option<&'static usize>{resolve(list,r,3)}
}
mod barriers {
    use super::*;
    pub fn title_transition(list:&List,r:usize,sub:u32,b:u32,a:u32){assert_eq!(sub,u32::MAX);list.event(1,r,b,a);}
}
struct Count;
static ENABLED:AtomicBool=AtomicBool::new(false);
static CALLS:AtomicUsize=AtomicUsize::new(0);static BYTES:AtomicUsize=AtomicUsize::new(0);
fn count(size:usize){if ENABLED.load(Relaxed){CALLS.fetch_add(1,Relaxed);BYTES.fetch_add(size,Relaxed);}}
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self,l:Layout)->*mut u8{count(l.size());unsafe{System.alloc(l)}}
    unsafe fn dealloc(&self,p:*mut u8,l:Layout){unsafe{System.dealloc(p,l)}}
    unsafe fn realloc(&self,p:*mut u8,l:Layout,n:usize)->*mut u8{count(n);unsafe{System.realloc(p,l,n)}}
}
#[global_allocator] static GA:Count=Count;
fn title(present:u8,side:u8,resolved:u8,ready:u8)->Title{
    Title{resources:std::array::from_fn(|i|{
        let bit=1<<i;let need=if i==6 {2}else{4};
        let id=if present&bit==0 {0}else{(i+1)|((side&bit!=0)as usize*16)|((resolved&bit!=0)as usize*32)};
        Res{resource:id as This,state:if ready&bit==0 {1<<8}else{need|1<<3}}
    })}
}
type Run=fn(&List,Title);
fn check(a:Title){
    let x=List{trace:Some(RefCell::new(Vec::new()))};let y=List{trace:Some(RefCell::new(Vec::new()))};
    before::run(&x,a);after::run(&y,a);
    assert_eq!(*x.trace.unwrap().borrow(),*y.trace.unwrap().borrow());
}
fn main(){
    use std::io::Write;
    let mut file=std::fs::File::create("fsr-barriers.txt").unwrap();
    for resolved in [127,125] {
        let list=List{trace:Some(RefCell::new(Vec::new()))};
        after::run(&list,title(127,127,resolved,0));
        for (k,r,b,a) in list.trace.unwrap().into_inner(){
            if k==1 {writeln!(file,"{} {} {}",(r&7)-1,b,a).unwrap();}
        }
    }
    for mask in 0u8..128 {for other in 0u8..128 {
        check(title(127,127,mask,other));check(title(mask,other,127,other));check(title(other,mask,other,!mask));
    }}
    println!("49152 resource scenarios: identical host resolution, dispatch resources, missing slots and barrier order/states.");
    for (name,args) in [("all transitions",title(127,127,127,0)),("already ready",title(127,127,127,127)),("missing depth",title(127,127,125,0))] {
        let list=List{trace:None};let runs:[Run;2]=[before::run,after::run];
        for (index,run) in runs.into_iter().enumerate() {
            CALLS.store(0,Relaxed);BYTES.store(0,Relaxed);ENABLED.store(true,Relaxed);
            for _ in 0..1000 {run(&list,black_box(args));}
            ENABLED.store(false,Relaxed);println!("{name} {}: {:.1} allocations, {:.1} requested bytes / call",["before","after"][index],CALLS.load(Relaxed) as f64/1000.,BYTES.load(Relaxed) as f64/1000.);
            if index==1 {assert_eq!(CALLS.load(Relaxed),0);}
        }
        let mut samples=[[0u128;7];2];let reps=500000;
        for s in 0..7 {for k in 0..2 {let j=(s+k)%2;let now=Instant::now();for _ in 0..reps {runs[j](&list,black_box(args));}samples[j][s]=now.elapsed().as_nanos();}}
        for row in &mut samples {row.sort();}
        println!("{name}: median of seven x {reps} calls: {:.2} ns before, {:.2} ns after",samples[0][3] as f64/reps as f64,samples[1][3] as f64/reps as f64);
    }
}
'''
with tempfile.TemporaryDirectory() as scratch:
    folder = Path(scratch)
    rs = folder / "fsr_replay.rs"
    rs.write_text(COMMON + variant("before",BASE) + variant("after",HEAD), encoding="utf-8")
    exe=folder/("fsr_replay.exe" if os.name=="nt" else "fsr_replay")
    subprocess.run([os.getenv("REPLAY_RUSTC","rustc"),"--edition=2024","-C","opt-level=3",str(rs),"-o",str(exe)],check=True)
    subprocess.run([str(exe)],check=True)
